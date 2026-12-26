// Make both small inline buckets and an out-of-line tree with overflow pages.
package main

import (
	"bytes"
	"errors"
	"fmt"
	bolt "go.etcd.io/bbolt"
	"os"
	"strconv"
)

func must(err error) {
	if err != nil {
		panic(err)
	}
}
func main() {
	size, err := strconv.Atoi(os.Args[2])
	must(err)
	db, err := bolt.Open(os.Args[1], 0600, &bolt.Options{PageSize: size})
	must(err)
	if len(os.Args) == 3 {
		must(db.Update(func(t *bolt.Tx) error {
			top, err := t.CreateBucket([]byte("data"))
			must(err)
			nested, err := top.CreateBucket([]byte("inner"))
			must(err)
			child, err := nested.CreateBucket([]byte("k\"v"))
			must(err)
			must(child.Put([]byte{0, 255}, []byte{0, 1, 2, 127, 255}))
			must(child.Put([]byte("键"), []byte("值")))
			must(nested.Put([]byte("marker"), []byte("before")))
			for i := 0; i < 1700; i++ {
				must(top.Put([]byte(fmt.Sprintf("item%05d", i)), bytes.Repeat([]byte("xyz"), i%15+1)))
			}
			must(top.Put([]byte("tail"), bytes.Repeat([]byte("w"), 25000)))
			side, err := t.CreateBucket([]byte("extra"))
			must(err)
			must(side.Put([]byte("small"), []byte{}))
			return side.SetSequence(123)
		}))
		rollback := errors.New("discard")
		if db.Update(func(t *bolt.Tx) error {
			must(t.Bucket([]byte("data")).Delete([]byte("item00000")))
			return rollback
		}) != rollback {
			panic("rollback")
		}
		must(db.Update(func(t *bolt.Tx) error {
			b := t.Bucket([]byte("data"))
			must(b.Delete([]byte("item00001")))
			return b.Bucket([]byte("inner")).Put([]byte("marker"), []byte("after"))
		}))
	}
	must(db.Close())
}
