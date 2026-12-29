// c++ -std=c++17 -O2 -fno-rtti -Wall -Wextra -Werror -I"$UP/leveldb/include" db_fixture.cc "$UP/level-build/libleveldb.a" -pthread -o db_fixture
#include <filesystem>
#include <fstream>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <sys/stat.h>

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

std::unique_ptr<DB> open_db(const fs::path& path, bool fresh = false) {
  Options options;
  options.create_if_missing = fresh;
  options.error_if_exists = fresh;
  options.paranoid_checks = true;
  options.compression = kNoCompression;
  DB* raw = nullptr;
  check(DB::Open(options, path.string(), &raw));
  return std::unique_ptr<DB>(raw);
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

void emit(DB& db) {
  ReadOptions ro;
  ro.verify_checksums = true;
  std::unique_ptr<Iterator> it(db.NewIterator(ro));
  for (it->SeekToFirst(); it->Valid(); it->Next())
    std::cout << encode(it->key()) << '=' << encode(it->value()) << '\n';
  check(it->status());
  require(bool(std::cout.flush()), "stdout error");
}

fs::path single_file(const fs::path& path, const string& ext) {
  fs::path file;
  for (const auto& e : fs::directory_iterator(path)) {
    if (e.path().extension() != ext) continue;
    require(file.empty(), "multiple files with extension " + ext);
    file = e.path();
  }
  require(!file.empty() && fs::file_size(file) > 0, "missing data in " + ext);
  return file;
}

// Restore an obsolete file under its original number. Its deleted key has
// no surviving tombstone, so scanning all files would resurrect that key.
void stale(const fs::path& path, bool table) {
  const WriteOptions wo;
  auto db = open_db(path, true);
  check(db->Put(wo, "gone", "obsolete"));
  check(db->Put(wo, "kept", "still here"));
  if (table) db->CompactRange(nullptr, nullptr);
  db.reset();
  const auto old = single_file(path, table ? ".ldb" : ".log");
  const auto backup = path / "backup.tmp";
  fs::copy_file(old, backup);
  db = open_db(path);
  check(db->Delete(wo, "gone"));
  db->CompactRange(nullptr, nullptr);
  db.reset();
  require(!fs::exists(old) && fs::exists(backup), "expected an obsolete file");
  fs::rename(backup, old);
}

void populate(const fs::path& path, const string& mode) {
  if (mode == "stale-table" || mode == "stale-wal") {
    stale(path, mode == "stale-table");
    return;
  }
  auto db = open_db(path, true);
  const WriteOptions wo;
  if (mode == "empty") return;
  if (mode == "wal" || mode == "unrelated") {
    check(db->Put(wo, "a", "one"));
    check(db->Put(wo, "ab", "two"));
    WriteBatch batch;
    batch.Delete("a");
    batch.Put("a", "replacement");
    batch.Delete("ab");
    batch.Put("abc", "");
    check(db->Write(wo, &batch));
    if (mode == "unrelated") {
      db.reset();
      require(bool((std::ofstream(path / "notes.txt") << "private fixture\n").flush()),
              "notes write failed");
      fs::copy_file(single_file(path, ".log"), path / "archived.log.bak");
    }
    return;
  }
  if (mode == "binary" || mode == "long") {
    check(db->Put(wo, "", ""));
    check(db->Put(wo, string("\0", 1), "prefix"));
    check(db->Put(wo, string("\0\xff", 2), string("\0\n\xff=", 4)));
    check(db->Put(wo, "\xff", "\x80"));
    if (mode == "long") check(db->Put(wo, "long-table", string(70001, '\x80')));
    db->CompactRange(nullptr, nullptr);
    check(db->Delete(wo, string("\0", 1)));
    check(db->Put(wo, "\x80", string("=\n\0", 3)));
    if (mode == "long") check(db->Put(wo, "long-log", string(66000, '\xff')));
    return;
  }
  if (mode == "multi") {
    // Non-overlapping ranges survive full compaction as separate files.
    for (const string prefix : {"a", "b", "c"}) {
      for (int i = 100; i < 180; ++i)
        check(db->Put(wo, prefix + std::to_string(i), string(80, prefix[0])));
      db->CompactRange(nullptr, nullptr);
    }
    check(db->Put(wo, "a100", "new"));
    check(db->Delete(wo, "b149"));
    check(db->Put(wo, "c180", "tail"));
    return;
  }
  require(mode == "table" || mode == "rounds", "unknown case");
  check(db->Put(wo, "keep", "first"));
  check(db->Put(wo, "swap", "first"));
  check(db->Put(wo, "remove", "first"));
  db->CompactRange(nullptr, nullptr);
  if (mode == "table") return;
  check(db->Put(wo, "swap", "second"));
  check(db->Delete(wo, "remove"));
  check(db->Put(wo, "return", "second"));
  db->CompactRange(nullptr, nullptr);
  check(db->Delete(wo, "return"));
  check(db->Put(wo, "swap", "third"));
  db->CompactRange(nullptr, nullptr);
  check(db->Put(wo, "return", "last"));
  check(db->Delete(wo, "swap"));
}

int main(int argc, char** argv) try {
  require(argc == 3, "usage: db_fixture CASE NEW_DIRECTORY");
  const fs::path root = argv[2];
  require(::mkdir(root.c_str(), 0700) == 0, "expected a new private directory");
  const auto input = root / "input";
  populate(input, argv[1]);
  // Opening a DB can rewrite its WAL and MANIFEST. Recover a separate copy.
  const auto oracle = root / "oracle";
  fs::copy(input, oracle, fs::copy_options::recursive);
  emit(*open_db(oracle));
  return 0;
} catch (const std::exception& e) {
  std::cerr << e.what() << '\n';
  return 1;
}
