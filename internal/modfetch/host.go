package modfetch

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"os/exec"
	"path"
	"strconv"
	"strings"
	"time"

	"github.com/nomi-language/nomi/internal/modcache"
)

// host is how nomi reads the repositories of one host: the URL of its
// root, the form of a tag's archive URL, and how many elements a
// repository's path there has.
type host struct {
	// base is the host's root URL, `https://github.com`.
	base string
	// archive is the URL of the tar.gz of repository path p at tag.
	archive func(base, p, tag string) string
	// depth is the number of path elements of a repository on the host,
	// or 0 when it varies (GitLab's groups) and `nomi add` finds the
	// repository by asking for ever-shorter prefixes.
	depth int
	// bare is set when the advertisement's URL has no `.git` (sourcehut).
	bare bool
	// git is set for a host read through git alone, at base.
	git bool
}

// knownHosts are the hosts nomi reads over HTTPS without git: their tag
// advertisement and their archive of a tag. Any other host is read through
// git.
var knownHosts = map[string]host{
	"github.com": {base: "https://github.com", depth: 2, archive: func(base, p, tag string) string {
		return base + "/" + p + "/archive/refs/tags/" + tag + ".tar.gz"
	}},
	"gitlab.com": {base: "https://gitlab.com", archive: func(base, p, tag string) string {
		return base + "/" + p + "/-/archive/" + tag + "/" + path.Base(p) + "-" + tag + ".tar.gz"
	}},
	"codeberg.org": {base: "https://codeberg.org", depth: 2, archive: func(base, p, tag string) string {
		return base + "/" + p + "/archive/" + tag + ".tar.gz"
	}},
	"bitbucket.org": {base: "https://bitbucket.org", depth: 2, archive: func(base, p, tag string) string {
		return base + "/" + p + "/get/" + tag + ".tar.gz"
	}},
	"git.sr.ht": {base: "https://git.sr.ht", depth: 2, bare: true, archive: func(base, p, tag string) string {
		return base + "/" + p + "/archive/" + tag + ".tar.gz"
	}},
}

// hostTable is the hosts nomi reads without git. A Go test replaces it to
// serve repositories from a server of its own.
var hostTable = knownHosts

// testHostsEnv maps hosts to a test's server, `example.com=http://127.0.0.1:5000`,
// pairs separated by commas: each host's repositories are read there with
// GitHub's archive form, and `nomi add` probes their paths. Tests set it
// for a `nomi` they start; nothing else needs it.
const testHostsEnv = "NOMI_TEST_MODULE_HOSTS"

// hostOf answers the host repo is on, and whether nomi reads it without
// git.
func hostOf(repo string) (string, host, bool) {
	name, _, _ := strings.Cut(repo, "/")
	if v := os.Getenv(testHostsEnv); v != "" {
		for _, pair := range strings.Split(v, ",") {
			if h, url, ok := strings.Cut(pair, "="); ok && h == name {
				return name, host{base: strings.TrimSuffix(url, "/"), archive: knownHosts["github.com"].archive}, true
			}
		}
	}
	h, ok := hostTable[name]
	return name, h, ok
}

// repoPath is repo without its host.
func repoPath(repo string) string {
	_, p, _ := strings.Cut(repo, "/")
	return p
}

// statusError is an HTTP answer other than 200.
type statusError struct {
	url    string
	status string
	code   int
}

func (e *statusError) Error() string { return "reading " + e.url + ": " + e.status }

// refused reports whether err is a host's answer that the repository is
// private or not there: 401, 403 or 404 (410 too). git, with the user's
// credentials, may still read it.
func refused(err error) bool {
	var s *statusError
	if !errors.As(err, &s) {
		return false
	}
	switch s.code {
	case http.StatusUnauthorized, http.StatusForbidden, http.StatusNotFound, http.StatusGone:
		return true
	}
	return false
}

var httpClient = &http.Client{Timeout: 10 * time.Minute}

// get answers the body of url. The caller closes it.
func get(url string) (io.ReadCloser, error) {
	req, err := http.NewRequest(http.MethodGet, url, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", "nomi")
	resp, err := httpClient.Do(req)
	if err != nil {
		return nil, fmt.Errorf("reading %s: %w", url, errors.Unwrap(err))
	}
	if resp.StatusCode != http.StatusOK {
		resp.Body.Close()
		return nil, &statusError{url: url, status: resp.Status, code: resp.StatusCode}
	}
	return resp.Body, nil
}

// maxAdvertisement bounds a tag advertisement.
const maxAdvertisement = 64 << 20

// ref is one ref an advertisement or `git ls-remote` names: its name and
// the object it names.
type ref struct{ name, object string }

// httpRefs reads the refs the host h advertises for the repository at
// path p over git's smart HTTP protocol, version 0: no Git-Protocol header
// is sent, so every server answers the one form.
func httpRefs(h host, p string) ([]ref, error) {
	url := h.base + "/" + p
	if !h.bare {
		url += ".git"
	}
	url += "/info/refs?service=git-upload-pack"
	body, err := get(url)
	if err != nil {
		return nil, err
	}
	defer body.Close()
	data, err := io.ReadAll(io.LimitReader(body, maxAdvertisement))
	if err != nil {
		return nil, fmt.Errorf("reading %s: %w", url, err)
	}
	refs, err := parseAdvertisement(data)
	if err != nil {
		return nil, fmt.Errorf("reading %s: %w", url, err)
	}
	return refs, nil
}

// parseAdvertisement reads the refs of a git-upload-pack advertisement:
// pkt-lines, each a four-digit hex length that counts itself, `0000` a
// flush; the service line, then `<object> <ref>` per line, the first with
// its capabilities after a NUL.
func parseAdvertisement(data []byte) ([]ref, error) {
	var refs []ref
	for len(data) > 0 {
		if len(data) < 4 {
			return nil, errors.New("the tag advertisement ends inside a line")
		}
		n, err := strconv.ParseUint(string(data[:4]), 16, 16)
		if err != nil {
			return nil, fmt.Errorf("the tag advertisement has a line length %q", data[:4])
		}
		if n == 0 {
			data = data[4:]
			continue
		}
		if n < 4 || int(n) > len(data) {
			return nil, errors.New("the tag advertisement ends inside a line")
		}
		line := string(data[4:n])
		data = data[n:]
		line = strings.TrimSuffix(line, "\n")
		if strings.HasPrefix(line, "#") {
			continue
		}
		line, _, _ = strings.Cut(line, "\x00")
		object, name, ok := strings.Cut(line, " ")
		if !ok {
			return nil, fmt.Errorf("the tag advertisement has a line %q", line)
		}
		refs = append(refs, ref{name: name, object: object})
	}
	return refs, nil
}

// tagCommits is the commit each version tag among refs names: a tag
// object's peeled commit (`<tag>^{}`), else the object a lightweight tag
// names. A tag that is not a version (IsVersion) is left out.
func tagCommits(refs []ref) map[string]string {
	direct, peeled := map[string]string{}, map[string]string{}
	for _, r := range refs {
		tag, ok := strings.CutPrefix(r.name, "refs/tags/")
		if !ok {
			continue
		}
		if t, ok := strings.CutSuffix(tag, "^{}"); ok {
			peeled[t] = r.object
		} else {
			direct[tag] = r.object
		}
	}
	out := map[string]string{}
	for tag, object := range direct {
		if !modcache.IsVersion(tag) {
			continue
		}
		if c, ok := peeled[tag]; ok {
			object = c
		}
		out[tag] = object
	}
	return out
}

// gitURL is the URL git reads repo from: under its host's root for a host
// in the table, which is https://<repo> for each known host, else
// https://<repo>.
func gitURL(repo string) string {
	if _, h, ok := hostOf(repo); ok {
		return h.base + "/" + repoPath(repo)
	}
	return "https://" + repo
}

// noGitError is a repository nomi can read only through git, with no git
// on PATH. cause is the host's refusal that sent it to git, if any, so a
// probe of a prefix that is no repository reads as refused.
type noGitError struct {
	repo, why string
	cause     error
}

func (e *noGitError) Error() string {
	return fmt.Sprintf("repository %s %s, and git is not on PATH", e.repo, e.why)
}

func (e *noGitError) Unwrap() error { return e.cause }

// refusedError is the error for repo, which its known host refused with
// err, when git, which reads a private repository with the user's
// credentials, is not on PATH.
func refusedError(repo, host string, err error) error {
	var s *statusError
	errors.As(err, &s)
	return &noGitError{repo: repo, why: "was refused by " + host + " (" + s.status + "), as a private repository is, which nomi reads through git", cause: err}

}

// gitError is a git command that failed, with what it said.
type gitError struct{ args, detail string }

func (e *gitError) Error() string { return "git " + e.args + ": " + e.detail }

// git runs git with args and answers its standard output. git reads the
// user's configuration, so their credential helpers answer for a private
// repository; it never prompts on the terminal, so a probe of a path that
// is no repository fails instead of waiting.
func git(dir string, args ...string) ([]byte, error) {
	bin, err := exec.LookPath("git")
	if err != nil {
		return nil, err
	}
	cmd := exec.Command(bin, args...)
	cmd.Dir = dir
	cmd.Env = append(os.Environ(), "GIT_TERMINAL_PROMPT=0")
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	if err := cmd.Run(); err != nil {
		detail := strings.TrimSpace(stderr.String())
		if detail == "" {
			detail = err.Error()
		}
		return nil, &gitError{args: strings.Join(args, " "), detail: detail}
	}
	return stdout.Bytes(), nil
}

// gitRefs reads repo's tags with `git ls-remote --tags`.
func gitRefs(repo string) ([]ref, error) {
	out, err := git("", "ls-remote", "--tags", gitURL(repo))
	if err != nil {
		return nil, err
	}
	var refs []ref
	for _, line := range strings.Split(string(out), "\n") {
		if object, name, ok := strings.Cut(strings.TrimSpace(line), "\t"); ok {
			refs = append(refs, ref{name: name, object: object})
		}
	}
	return refs, nil
}

// hasGit reports whether git is on PATH.
func hasGit() bool {
	_, err := exec.LookPath("git")
	return err == nil
}

// gitArchive fetches tag of repo at depth 1 into a temporary repository
// and answers `git archive` of it, a tar whose one top directory is
// `tag/`. The caller closes the reader, which removes the repository.
func gitArchive(repo, tag string) (io.ReadCloser, error) {
	tmp, err := os.MkdirTemp("", "nomi-git-")
	if err != nil {
		return nil, err
	}
	steps := [][]string{
		{"init", "-q"},
		{"fetch", "-q", "--depth", "1", gitURL(repo), "refs/tags/" + tag},
	}
	for _, args := range steps {
		if _, err := git(tmp, args...); err != nil {
			os.RemoveAll(tmp)
			return nil, err
		}
	}
	out, err := git(tmp, "archive", "--format=tar", "--prefix="+tag+"/", "FETCH_HEAD")
	os.RemoveAll(tmp)
	if err != nil {
		return nil, err
	}
	return io.NopCloser(bytes.NewReader(out)), nil
}
