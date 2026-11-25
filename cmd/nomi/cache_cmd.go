package main

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"text/tabwriter"

	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/internal/hoverdoc"
	"github.com/nomi-language/nomi/internal/pkgcache"
	"github.com/nomi-language/nomi/internal/runners"
	"github.com/nomi-language/nomi/internal/stdcache"
)

const cacheUsage = `usage: nomi cache [clean [packages|artifacts|runners|std]]

nomi cache prints each cache's directory and the size of what it holds.
nomi cache clean removes what every cache holds, and with a name, what
that cache holds. It refuses a directory a cache's environment variable
names that holds anything the cache does not write, and removes nothing.`

// cache is one of the directories `nomi cache` lists and cleans: where it
// is, the variable that moves it, and what decides whether a directory
// that variable names holds anything the cache does not write.
type cache struct {
	name    string
	env     string
	dir     func() (string, error)
	foreign func(dir string) (string, error)
}

// caches is every cache `nomi` keeps, in the order `nomi cache` lists them.
var caches = []cache{
	{"packages", pkgcache.CacheEnv, pkgcache.Root, pkgcache.Foreign},
	{"artifacts", artifactcache.RootEnv, func() (string, error) { return artifactcache.Root(), nil }, artifactcache.Foreign},
	{"runners", runners.CacheRootEnv, runners.CacheRoot, runners.Foreign},
	{"std", stdcache.RootEnv, func() (string, error) { return stdcache.DefaultRoot(), nil }, stdcache.Foreign},
}

// runCache is `nomi cache`, and `nomi cache clean [name]`.
func runCache(w io.Writer, args []string) error {
	switch {
	case len(args) == 0:
		return listCaches(w)
	case args[0] == "clean" && len(args) <= 2:
		chosen := caches
		if len(args) == 2 {
			chosen = nil
			for _, c := range caches {
				if c.name == args[1] {
					chosen = []cache{c}
				}
			}
			if chosen == nil {
				return fmt.Errorf("nomi cache clean: no cache is named %q; the caches are packages, artifacts, runners and std", args[1])
			}
		}
		return cleanCaches(w, chosen)
	}
	return errors.New(cacheUsage)
}

// listCaches prints each cache's directory and the size of its files.
func listCaches(w io.Writer) error {
	tw := tabwriter.NewWriter(w, 0, 0, 2, ' ', 0)
	for _, c := range caches {
		dir, err := c.dir()
		if err != nil {
			return fmt.Errorf("nomi cache: %s: %w", c.name, err)
		}
		if dir == "" {
			fmt.Fprintf(tw, "%s\toff (%s=off)\n", c.name, c.env)
			continue
		}
		size, err := treeSize(dir)
		if err != nil {
			return fmt.Errorf("nomi cache: %s: %w", c.name, err)
		}
		fmt.Fprintf(tw, "%s\t%s\t%s\n", c.name, dir, sizeOrEmpty(size))
	}
	return tw.Flush()
}

// cleanCaches removes what each of chosen holds, keeping each cache's
// directory. Each directory a variable names is checked first, and one
// that holds an entry its cache does not write stops the command before
// anything is removed.
func cleanCaches(w io.Writer, chosen []cache) error {
	dirs := make([]string, len(chosen))
	for i, c := range chosen {
		dir, err := c.dir()
		if err != nil {
			return fmt.Errorf("nomi cache clean: %s: %w", c.name, err)
		}
		dirs[i] = dir
		if dir == "" || os.Getenv(c.env) == "" {
			continue
		}
		foreign, err := c.foreign(dir)
		if err != nil {
			return fmt.Errorf("nomi cache clean: %s: %w", c.name, err)
		}
		if foreign != "" {
			return fmt.Errorf("nomi cache clean: %s holds %s, which the %s cache does not write, so %s may name a directory "+
				"that is not the cache. Nothing was removed", dir, foreign, c.name, c.env)
		}
	}
	tw := tabwriter.NewWriter(w, 0, 0, 2, ' ', 0)
	var errs []error
	for i, c := range chosen {
		dir := dirs[i]
		if dir == "" {
			fmt.Fprintf(tw, "%s\toff (%s=off)\n", c.name, c.env)
			continue
		}
		size, err := treeSize(dir)
		if err == nil {
			err = removeEntries(dir)
		}
		switch {
		case err != nil:
			errs = append(errs, fmt.Errorf("nomi cache clean: %s: %w", c.name, err))
			fmt.Fprintf(tw, "%s\t%s\tnot all removed\n", c.name, dir)
		case size == 0:
			fmt.Fprintf(tw, "%s\t%s\tempty\n", c.name, dir)
		default:
			fmt.Fprintf(tw, "%s\t%s\tremoved %s\n", c.name, dir, hoverdoc.ByteSize(size))
		}
	}
	if err := tw.Flush(); err != nil {
		errs = append(errs, err)
	}
	return errors.Join(errs...)
}

// removeEntries removes everything dir holds, read-only trees included,
// and keeps dir. A dir that does not exist holds nothing.
func removeEntries(dir string) error {
	entries, err := os.ReadDir(dir)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	var errs []error
	for _, e := range entries {
		if err := artifactcache.RemoveTree(filepath.Join(dir, e.Name())); err != nil {
			errs = append(errs, err)
		}
	}
	return errors.Join(errs...)
}

// treeSize is the size of the regular files under dir, which links are not
// followed to; 0 when dir does not exist.
func treeSize(dir string) (int64, error) {
	var size int64
	err := filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			if p == dir && errors.Is(err, fs.ErrNotExist) {
				return fs.SkipAll
			}
			return err
		}
		if d.Type().IsRegular() {
			info, err := d.Info()
			if err != nil {
				return err
			}
			size += info.Size()
		}
		return nil
	})
	return size, err
}

// sizeOrEmpty is size for a reader, or `empty` for none.
func sizeOrEmpty(size int64) string {
	if size == 0 {
		return "empty"
	}
	return hoverdoc.ByteSize(size)
}
