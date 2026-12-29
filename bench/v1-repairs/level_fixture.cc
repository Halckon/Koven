#include <cstdio>
#include <string>
#include "leveldb/comparator.h"
#include "leveldb/db.h"

class Named final : public leveldb::Comparator {
 public:
  explicit Named(std::string n) : name(n) {}
  int Compare(const leveldb::Slice& a, const leveldb::Slice& b) const override {
    return a.compare(b);
  }
  const char* Name() const override { return name.c_str(); }
  void FindShortestSeparator(std::string*, const leveldb::Slice&) const override {}
  void FindShortSuccessor(std::string*) const override {}
 private:
  const std::string name;
};

int main(int argc, char** argv) {
  if (argc != 3) return 2;
  const std::string mode = argv[2];
  std::string name = "记录.比较器.v1";
  if (mode == "binary") name += "\xff\x80";
  if (mode == "large") name = std::string(65525, 'a') + name;
  Named comparator(name);
  leveldb::Options options;
  options.create_if_missing = true;
  options.error_if_exists = true;
  options.comparator = &comparator;
  if (mode == "table") options.compression = leveldb::kNoCompression;
  leveldb::DB* db = nullptr;
  auto status = leveldb::DB::Open(options, argv[1], &db);
  if (status.ok()) status = db->Put(leveldb::WriteOptions(), "key", "value");
  if (status.ok() && mode == "table") db->CompactRange(nullptr, nullptr);
  delete db;
  if (!status.ok()) std::fprintf(stderr, "%s\n", status.ToString().c_str());
  return status.ok() ? 0 : 1;
}
