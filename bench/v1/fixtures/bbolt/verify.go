// Inspect every key/value, bucket path and sequence using bbolt itself.
// The mutation test is invoked only on a disposable copy inside the suite.
package main

import (
	"crypto/sha256"
	"encoding/binary"
	"fmt"
	"hash"
	"os"

	bolt "go.etcd.io/bbolt"
)

func check(err error) {
	if err != nil {
		panic(err)
	}
}

func put(h hash.Hash, n uint64) {
	check(binary.Write(h, binary.LittleEndian, n))
}

func scan(h hash.Hash, b *bolt.Bucket) (int, int) {
	buckets, keys := 1, 0
	h.Write([]byte{'['})
	put(h, b.Sequence())
	check(b.ForEach(func(k, v []byte) error {
		put(h, uint64(len(k)))
		h.Write(k)
		if v == nil {
			nb, nk := scan(h, b.Bucket(k))
			buckets += nb
			keys += nk
		} else {
			h.Write([]byte{'v'})
			put(h, uint64(len(v)))
			h.Write(v)
			keys++
		}
		return nil
	}))
	h.Write([]byte{']'})
	return buckets, keys
}

func inspect(path string) string {
	db, err := bolt.Open(path, 0400, &bolt.Options{ReadOnly: true})
	check(err)
	defer db.Close()
	h := sha256.New()
	buckets, keys := 0, 0
	check(db.View(func(tx *bolt.Tx) error {
		for issue := range tx.Check() {
			check(issue)
		}
		return tx.ForEach(func(k []byte, b *bolt.Bucket) error {
			put(h, uint64(len(k)))
			h.Write(k)
			nb, nk := scan(h, b)
			buckets += nb
			keys += nk
			return nil
		})
	}))
	return fmt.Sprintf("%d %d %x", buckets, keys, h.Sum(nil))
}

func main() {
	path := os.Args[1]
	before := inspect(path)
	if len(os.Args) == 3 && os.Args[2] == "append-reopen" {
		db, err := bolt.Open(path, 0600, nil)
		check(err)
		name := []byte("disposable-append")
		value := []byte("write, close and reopen")
		check(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket(name)
			if err != nil {
				return err
			}
			return b.Put(name, value)
		}))
		check(db.Close())
		db, err = bolt.Open(path, 0600, nil)
		check(err)
		check(db.Update(func(tx *bolt.Tx) error {
			b := tx.Bucket(name)
			if b == nil || string(b.Get(name)) != string(value) {
				return fmt.Errorf("cannot reopen appended data")
			}
			return tx.DeleteBucket(name)
		}))
		check(db.Close())
		if inspect(path) != before {
			panic("lost original data after write")
		}
	}
	fmt.Println(before)
}
