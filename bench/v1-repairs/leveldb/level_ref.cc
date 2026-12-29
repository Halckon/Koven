#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <sys/stat.h>
#ifdef __APPLE__
#include <mach-o/dyld.h>
#endif
#include "db/filename.h"
#include "leveldb/db.h"
#include "leveldb/write_batch.h"

namespace fs = std::filesystem;
using namespace leveldb;
using std::string;

void require(bool ok, const string& msg) {
  if (!ok) throw std::runtime_error(msg);
}

void check(const Status& status) {
  if (!status.ok()) throw std::runtime_error(status.ToString());
}

string decode(const string& hex) {
  auto digit = [](char c) -> int {
    if ('0' <= c && c <= '9') return c - '0';
    if ('a' <= c && c <= 'f') return c - 'a' + 10;
    if ('A' <= c && c <= 'F') return c - 'A' + 10;
    throw std::runtime_error("invalid hex digit");
  };
  require(hex.size() % 2 == 0, "odd hex length");
  string out;
  for (size_t i = 0; i < hex.size(); i += 2)
    out += char(16 * digit(hex[i]) + digit(hex[i+1]));
  return out;
}

string encode(Slice data) {
  constexpr char digits[] = "0123456789abcdef";
  string out;
  for (size_t i = 0; i < data.size(); ++i) {
    unsigned char c = data[i];
    out += digits[c >> 4];
    out += digits[c & 15];
  }
  return out;
}

void write_batches(DB& db) {
  WriteBatch batch;
  bool pending = false;
  auto flush = [&] {
    if (pending) check(db.Write(WriteOptions(), &batch));
    batch.Clear();
    pending = false;
  };
  for (string line; std::getline(std::cin, line);) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    if (line.empty()) { flush(); continue; }
    if (line[0] == 'D') {
      batch.Delete(decode(line.substr(1)));
    } else {
      auto eq = line.find('=');
      require(line[0] == 'P' && eq != string::npos, "expected Phex=hex or Dhex");
      batch.Put(decode(line.substr(1, eq-1)), decode(line.substr(eq+1)));
    }
    pending = true;
  }
  require(std::cin.eof(), "stdin error");
  flush();
}

void check_manifest(const fs::path& path) {
  std::ifstream current(path / "CURRENT");
  string name;
  uint64_t number;
  FileType type;
  require(std::getline(current, name) && !current.eof() && current.peek() == EOF &&
          ParseFileName(name, &number, &type) && type == kDescriptorFile &&
          fs::file_size(path / name) > 0, "invalid CURRENT or missing MANIFEST");
}

fs::path executable_dir() {
#ifdef __APPLE__
  uint32_t size = 0;
  _NSGetExecutablePath(nullptr, &size);
  string buffer(size, '\0');
  require(_NSGetExecutablePath(buffer.data(), &size) == 0, "missing executable path");
  return fs::canonical(buffer.c_str()).parent_path();
#else
  return fs::canonical("/proc/self/exe").parent_path();
#endif
}

// DB::Open rewrites files even on read. Use a private tree with no concurrent writers.
fs::path scratch_path(const fs::path& input) {
  const auto root = executable_dir();
  const auto path = fs::canonical(input.parent_path()) / input.filename();
  const auto rel = path.lexically_relative(root);
  require(input.has_filename() && input.filename() != "." && input.filename() != ".." &&
          !rel.empty() && *rel.begin() != ".." && path != root && !fs::is_symlink(path) &&
          path.string().find('\n') == string::npos,
          "expected a scratch DB under " + root.string());
  return path;
}

int main(int argc, char** argv) try {
  require(argc == 3, "usage: level-ref init|put|read PATH");
  string mode = argv[1];
  require(mode == "init" || mode == "put" || mode == "read", "invalid mode");
  const auto path = scratch_path(fs::absolute(argv[2]));
  const auto marker = path / ".level-ref";
  bool fresh = !fs::exists(path);
  if (fresh) {
    require(mode != "read" && ::mkdir(path.c_str(), 0700) == 0, "cannot create scratch DB");
    require(bool((std::ofstream(marker) << path.string()).flush()), "marker write failed");
  } else {
    require(mode != "init", "DB already exists");
    for (const auto& e : fs::directory_iterator(path))
      require(!e.is_symlink() && e.is_regular_file() && fs::hard_link_count(e) == 1,
              "unsafe DB entry");
    string saved;
    std::ifstream ownership(marker);
    require(std::getline(ownership, saved) && ownership.eof() && saved == path.string(),
            "unowned DB");
    check_manifest(path);
  }
  Options options;
  options.create_if_missing = fresh;
  options.error_if_exists = fresh;
  options.paranoid_checks = true;
  DB* raw = nullptr;
  check(DB::Open(options, path.string(), &raw));
  std::unique_ptr<DB> db(raw);
  if (mode == "put") {
    write_batches(*db);
  } else {
    ReadOptions ro;
    ro.verify_checksums = true;
    std::unique_ptr<Iterator> it(db->NewIterator(ro));
    for (it->SeekToFirst(); it->Valid(); it->Next()) {
      require(mode == "read", "new DB has user keys");
      std::cout << encode(it->key()) << '=' << encode(it->value()) << '\n';
    }
    check(it->status());
  }
  db.reset();
  if (mode == "init") {
    check_manifest(path);
    uint64_t latest = 0;
    for (const auto& e : fs::directory_iterator(path)) {
      uint64_t number;
      FileType type;
      if (ParseFileName(e.path().filename().string(), &number, &type) &&
          type == kLogFile && number > latest) latest = number;
    }
    require(latest > 0, "missing WAL");
    fs::path log = LogFileName(path.string(), latest);
    require(fs::file_size(log) == 0, "initial WAL not empty");
    std::cout << log.filename().string() << '\n';
  }
  require(bool(std::cout.flush()), "stdout error");
  return 0;
} catch (const std::exception& e) {
  std::cerr << e.what() << '\n';
  return 1;
}
