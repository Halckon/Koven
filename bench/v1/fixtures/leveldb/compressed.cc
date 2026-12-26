// Feed real byte corpora through TableBuilder's block compressor. Entries
// have a valid internal key trailer so leveldbutil exercises the value path.
#include "leveldb/env.h"
#include "leveldb/table_builder.h"
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iterator>
#include <string>

static void check(const leveldb::Status& s) {
  if (!s.ok()) {
    std::fprintf(stderr, "%s\n", s.ToString().c_str());
    std::exit(1);
  }
}

int main(int argc, char** argv) {
  if (argc != 5) return 2;
  leveldb::Options options;
  options.block_size = std::strtoul(argv[4], nullptr, 10);
  options.compression = argv[3][0] == '1' ? leveldb::kSnappyCompression
                                           : leveldb::kZstdCompression;
  std::ifstream file(argv[1], std::ios::binary);
  const std::string bytes((std::istreambuf_iterator<char>(file)), {});
  if (bytes.empty() || options.block_size < 128) return 1;
  leveldb::WritableFile* out = nullptr;
  check(options.env->NewWritableFile(argv[2], &out));
  leveldb::TableBuilder table(options, out);
  // Large single values exercise multi-block frames. A run of small rows
  // also exercises the restart index, including compressed index blocks.
  size_t pos = 0;
  unsigned row = 0;
  while (pos < bytes.size()) {
    char ordinal[64];
    std::snprintf(ordinal, sizeof(ordinal), "table/fixture/row-%08u", row++);
    std::string key(ordinal);
    key.append("\x01\x02\x00\x00\x00\x00\x00\x00", 8);
    const size_t chunk = options.block_size > 65536 ? bytes.size() : 79 + row % 113;
    table.Add(key, bytes.substr(pos, chunk));
    pos += chunk;
  }
  check(table.Finish());
  check(out->Close());
  delete out;
}
