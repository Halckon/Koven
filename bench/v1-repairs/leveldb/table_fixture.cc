// Build a multi-block table with the pinned LevelDB internal key comparator.
#include <cstdio>
#include <memory>
#include <string>
#include <sys/stat.h>

#include "db/dbformat.h"
#include "leveldb/env.h"
#include "leveldb/filter_policy.h"
#include "leveldb/table_builder.h"

using namespace leveldb;

int main(int argc, char** argv) {
  if (argc != 2 || ::mkdir(argv[1], 0700) != 0) {
    std::fprintf(stderr, "expected a new private directory\n");
    return 2;
  }
  InternalKeyComparator cmp(BytewiseComparator());
  std::unique_ptr<const FilterPolicy> policy(NewBloomFilterPolicy(10));
  InternalFilterPolicy bloom(policy.get());
  Options options;
  options.comparator = &cmp;
  options.filter_policy = &bloom;
  options.compression = kNoCompression;
  options.block_size = 90;
  options.block_restart_interval = 2;

  WritableFile* raw = nullptr;
  auto status = options.env->NewWritableFile(std::string(argv[1]) + "/000007.ldb", &raw);
  std::unique_ptr<WritableFile> out(raw);
  if (status.ok()) {
    TableBuilder table(options, out.get());
    auto add = [&](Slice key, SequenceNumber seq, ValueType type, Slice value) {
      table.Add(InternalKey(key, seq, type).Encode(), value);
    };
    add("", 21, kTypeValue, "");
    add(Slice("\x00\x80", 2), 22, kTypeValue, Slice("\x00\xff", 2));
    add("a", 23, kTypeDeletion, "");
    add("a", 10, kTypeValue, "gone");
    add("b", 24, kTypeValue, "after");
    add("b", 11, kTypeDeletion, "");
    for (int i = 0; i < 100; ++i)
      add("c/" + std::to_string(100 + i), 25 + i, kTypeValue, std::to_string(i));
    add("\xff", kMaxSequenceNumber, kTypeValue, "last");
    status = table.Finish();
  }
  if (status.ok()) status = out->Close();
  if (!status.ok()) std::fprintf(stderr, "%s\n", status.ToString().c_str());
  return status.ok() ? 0 : 1;
}
