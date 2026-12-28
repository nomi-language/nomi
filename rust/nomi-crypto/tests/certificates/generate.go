//go:build ignore

// Writes what Go answers of certificates it makes, for tests/certificates.rs
// to hold nomi-crypto's x509 module to:
//
//	go run rust/nomi-crypto/tests/certificates/generate.go > rust/nomi-crypto/tests/certificates/cases.txt
//
// A case is a line of fields with tabs between them, the kind of case first
// and what Go answers last, which is empty where it refuses nothing. A
// certificate is hexadecimal, and a tab, a line's end and a backslash in a text
// have a backslash before them. With a number as its argument it also writes so
// many certificates with a few bytes changed.
package main

import (
	"bufio"
	"crypto"
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/asn1"
	"encoding/hex"
	"encoding/pem"
	"fmt"
	"math/big"
	mathrand "math/rand"
	"net"
	"os"
	"strconv"
	"strings"
	"time"
)

var out = bufio.NewWriter(os.Stdout)

func check(err error) {
	if err != nil {
		panic(err)
	}
}

func text(err error) string {
	if err == nil {
		return ""
	}
	return err.Error()
}

var escapes = strings.NewReplacer("\\", `\\`, "\t", `\t`, "\n", `\n`, "\r", `\r`)

func write(fields ...string) {
	for i, field := range fields {
		fields[i] = escapes.Replace(field)
	}
	fmt.Fprintln(out, strings.Join(fields, "\t"))
}

type node struct {
	c    *x509.Certificate
	key  crypto.Signer
	name string
}

var epoch = time.Date(2026, 1, 1, 0, 0, 0, 0, time.UTC)
var serial = int64(1)

func ec(c elliptic.Curve) crypto.Signer {
	key, err := ecdsa.GenerateKey(c, rand.Reader)
	check(err)
	return key
}

func make509(name string, by *node, key crypto.Signer, edit func(*x509.Certificate)) *node {
	serial++
	t := &x509.Certificate{
		SerialNumber: big.NewInt(serial),
		Subject:      pkix.Name{CommonName: name},
		NotBefore:    epoch.Add(-24 * time.Hour),
		NotAfter:     epoch.Add(24 * time.Hour),
	}
	if edit != nil {
		edit(t)
	}
	parent, signer := t, key
	if by != nil {
		parent, signer = by.c, by.key
	}
	der, err := x509.CreateCertificate(rand.Reader, t, parent, key.Public(), signer)
	check(err)
	c, err := x509.ParseCertificate(der)
	check(err)
	return &node{c, key, name}
}

func ca(t *x509.Certificate) {
	t.IsCA, t.BasicConstraintsValid = true, true
}

func names(names ...string) func(*x509.Certificate) {
	return func(t *x509.Certificate) {
		for _, n := range names {
			if ip := net.ParseIP(n); ip != nil {
				t.IPAddresses = append(t.IPAddresses, ip)
			} else {
				t.DNSNames = append(t.DNSNames, n)
			}
		}
	}
}

func info(c *x509.Certificate) string {
	nanos := func(t time.Time) string {
		n := new(big.Int).Mul(big.NewInt(t.Unix()), big.NewInt(1e9))
		return n.String()
	}
	parts := []string{c.Subject.String(), c.Issuer.String(), c.SerialNumber.String(), nanos(c.NotBefore), nanos(c.NotAfter)}
	return strings.Join(append(parts, c.DNSNames...), "|")
}

func parse(der []byte) {
	c, err := x509.ParseCertificate(der)
	if err != nil {
		write("parse", hex.EncodeToString(der), "refused", err.Error())
		return
	}
	write("parse", hex.EncodeToString(der), "read", info(c))
}

func host(n *node, hosts ...string) {
	for _, h := range hosts {
		write("host", hex.EncodeToString(n.c.Raw), h, text(n.c.VerifyHostname(h)))
	}
}

func pool(ns []*node) (*x509.CertPool, string) {
	p := x509.NewCertPool()
	var all []string
	for _, n := range ns {
		p.AddCert(n.c)
		all = append(all, hex.EncodeToString(n.c.Raw))
	}
	return p, strings.Join(all, ",")
}

func verify(leaf *node, h string, usage x509.ExtKeyUsage, now time.Time, roots, others []*node) {
	r, rs := pool(roots)
	i, is := pool(others)
	chains, err := leaf.c.Verify(x509.VerifyOptions{
		DNSName: h, Roots: r, Intermediates: i, CurrentTime: now, KeyUsages: []x509.ExtKeyUsage{usage},
	})
	kind := "server"
	if usage == x509.ExtKeyUsageClientAuth {
		kind = "client"
	}
	answer := text(err)
	if err == nil {
		var all []string
		for _, chain := range chains {
			var one []string
			for _, c := range chain {
				one = append(one, c.SerialNumber.String())
			}
			all = append(all, strings.Join(one, "-"))
		}
		answer = "chains " + strings.Join(all, " ")
	}
	_, offset := now.Zone()
	write("verify", hex.EncodeToString(leaf.c.Raw), rs, is, h, kind, strconv.FormatInt(now.Unix(), 10), strconv.Itoa(offset), answer)
}

func block(kind string, der []byte) string {
	return string(pem.EncodeToMemory(&pem.Block{Type: kind, Bytes: der}))
}

func pair(cert, key string) {
	_, err := tls.X509KeyPair([]byte(cert), []byte(key))
	write("pair", cert, key, text(err))
}

func main() {
	defer out.Flush()
	server, client := x509.ExtKeyUsageServerAuth, x509.ExtKeyUsageClientAuth
	rsaKey, err := rsa.GenerateKey(rand.Reader, 2048)
	check(err)
	_, edKey, err := ed25519.GenerateKey(rand.Reader)
	check(err)

	root := make509("root", nil, ec(elliptic.P256()), ca)
	same := make509("root", nil, ec(elliptic.P256()), ca)
	rsaRoot := make509("rsa root", nil, rsaKey, ca)
	pssRoot := make509("pss root", nil, rsaKey, func(t *x509.Certificate) {
		ca(t)
		t.SignatureAlgorithm = x509.SHA384WithRSAPSS
	})
	edRoot := make509("ed root", nil, edKey, ca)
	wideRoot := make509("wide root", nil, ec(elliptic.P521()), ca)
	unnamed := make509("", nil, ec(elliptic.P384()), func(t *x509.Certificate) {
		ca(t)
		t.Subject = pkix.Name{Organization: []string{"A \"firm\"", "B"}}
	})
	unnamed2 := make509("", nil, ec(elliptic.P384()), func(t *x509.Certificate) {
		ca(t)
		t.Subject = pkix.Name{Organization: []string{"A \"firm\"", "B"}}
	})
	old := make509("old", nil, ec(elliptic.P256()), func(t *x509.Certificate) {
		ca(t)
		t.NotAfter = epoch.Add(-time.Hour)
	})
	signless := make509("signless", nil, ec(elliptic.P256()), func(t *x509.Certificate) {
		ca(t)
		t.KeyUsage = x509.KeyUsageDigitalSignature
	})
	short := make509("short", nil, ec(elliptic.P256()), func(t *x509.Certificate) {
		ca(t)
		t.MaxPathLenZero = true
	})
	middle := make509("middle", root, ec(elliptic.P256()), ca)
	lower := make509("lower", middle, ec(elliptic.P384()), ca)
	underShort := make509("under short", short, ec(elliptic.P256()), ca)
	notCA := make509("not ca", root, ec(elliptic.P256()), nil)
	clientCA := make509("client ca", root, ec(elliptic.P256()), func(t *x509.Certificate) {
		ca(t)
		t.ExtKeyUsage = []x509.ExtKeyUsage{client}
	})

	leaf := make509("leaf", root, ec(elliptic.P256()), names("a.example", "*.b.example", "127.0.0.1", "::1"))
	deep := make509("deep", lower, ec(elliptic.P256()), names("deep.example"))
	all := []*node{root, rsaRoot, pssRoot, edRoot, wideRoot, unnamed, leaf, deep}
	for _, by := range []*node{rsaRoot, pssRoot, edRoot, wideRoot, unnamed} {
		n := make509("by "+by.name, by, ec(elliptic.P256()), names("x.example"))
		all = append(all, n)
		verify(n, "x.example", server, epoch, []*node{by}, nil)
		verify(n, "", server, epoch, []*node{root}, nil)
	}
	byUnnamed := make509("by unnamed", unnamed, ec(elliptic.P256()), names("x.example"))
	verify(byUnnamed, "", server, epoch, []*node{unnamed2}, nil)

	est := time.FixedZone("", -5*3600)
	verify(leaf, "a.example", server, epoch, []*node{root}, nil)
	verify(leaf, "c.example", server, epoch, []*node{root}, nil)
	verify(leaf, "a.example", server, epoch, []*node{same}, nil)
	verify(leaf, "a.example", server, epoch, []*node{same, root}, nil)
	verify(leaf, "a.example", server, epoch, nil, nil)
	verify(leaf, "a.example", server, epoch, []*node{leaf}, nil)
	verify(leaf, "a.example", server, epoch.Add(25*time.Hour), []*node{root}, nil)
	verify(leaf, "a.example", server, epoch.Add(25*time.Hour).In(est), []*node{root}, nil)
	verify(leaf, "a.example", server, epoch.Add(-25*time.Hour), []*node{root}, nil)
	verify(leaf, "", client, epoch, []*node{root}, nil)
	verify(deep, "deep.example", server, epoch, []*node{root}, []*node{lower, middle})
	verify(deep, "deep.example", server, epoch, []*node{root}, []*node{lower})
	verify(deep, "deep.example", server, epoch, []*node{root, middle}, []*node{lower, middle})
	for _, by := range []*node{old, signless, underShort, notCA, clientCA} {
		n := make509("by "+by.name, by, ec(elliptic.P256()), names("x.example"))
		verify(n, "", server, epoch, []*node{by}, nil)
		verify(n, "", client, epoch, []*node{by}, nil)
		verify(n, "", server, epoch, []*node{root, short}, []*node{by})
		verify(n, "", client, epoch, []*node{root, short}, []*node{by})
	}
	usedFor := func(u ...x509.ExtKeyUsage) *node {
		return make509("used", root, ec(elliptic.P256()), func(t *x509.Certificate) { t.ExtKeyUsage = u })
	}
	for _, n := range []*node{usedFor(server), usedFor(client), usedFor(x509.ExtKeyUsageAny), usedFor(x509.ExtKeyUsageOCSPSigning)} {
		verify(n, "", server, epoch, []*node{root}, nil)
		verify(n, "", client, epoch, []*node{root}, nil)
	}
	critical := make509("critical", root, ec(elliptic.P256()), func(t *x509.Certificate) {
		t.ExtraExtensions = []pkix.Extension{{Id: asn1.ObjectIdentifier{1, 2, 3, 4}, Critical: true, Value: []byte{5, 0}}}
	})
	verify(critical, "", server, epoch, []*node{root}, nil)
	all = append(all, critical)

	host(leaf, "a.example", "A.Example", "a.example.", "x.b.example", "x.y.b.example", "b.example",
		"127.0.0.1", "[127.0.0.1]", "127.0.0.2", "::1", "[::1]", "::2", "::ffff:127.0.0.1", "::1%lo", "", ".", "*", "leaf")
	host(root, "root", "ROOT.", "other", "127.0.0.1", "a b")
	odd := make509("odd", root, ec(elliptic.P256()), names("under_score.example", "-dash.example", "*", "a.*.example", "spaced name"))
	host(odd, "under_score.example", "-dash.example", "x", "*", "a.x.example", "a.*.example", "Spaced Name")
	var many []string
	for i := range 100 {
		many = append(many, fmt.Sprintf("n%d.example", i))
	}
	host(make509("many", root, ec(elliptic.P256()), names(many...)), "x.example", "127.0.0.1")

	t61 := asn1.RawValue{Tag: 20, Bytes: []byte("caf\xe9")}
	bmp := asn1.RawValue{Tag: 30, Bytes: []byte{0, 'h', 0x20, 0xac, 0, 0}}
	set := func(oid []int, v any) pkix.AttributeTypeAndValue {
		return pkix.AttributeTypeAndValue{Type: oid, Value: v}
	}
	named := make509("", nil, ec(elliptic.P256()), func(t *x509.Certificate) {
		t.Subject = pkix.Name{
			Country: []string{"US"}, Province: []string{"NY"}, Locality: []string{" New York "},
			StreetAddress: []string{"1, Main"}, PostalCode: []string{"10001"},
			Organization: []string{"#One", "Two+Three"}, OrganizationalUnit: []string{"a;b", "<c>"},
			CommonName: "say \"é\" \\", SerialNumber: "7",
			ExtraNames: nil,
		}
	})
	extra := make509("", nil, ec(elliptic.P256()), func(t *x509.Certificate) {
		t.Subject = pkix.Name{ExtraNames: []pkix.AttributeTypeAndValue{
			set([]int{2, 5, 4, 3}, "first"), set([]int{2, 5, 4, 3}, t61), set([]int{2, 5, 4, 10}, bmp),
			set([]int{1, 2, 840, 113549, 1, 9, 1}, "me@x.example"), set([]int{1, 2, 3}, 300),
			set([]int{1, 2, 4}, []byte{1, 2}), set([]int{1, 2, 5}, asn1.NullRawValue), set([]int{1, 2, 6}, true),
		}}
		t.NotBefore, t.NotAfter = time.Date(1950, 1, 1, 0, 0, 0, 0, time.UTC), time.Date(9999, 12, 31, 23, 59, 59, 0, time.UTC)
		t.EmailAddresses = []string{"me@x.example"}
		t.OCSPServer = []string{"http://ocsp.example"}
		t.CRLDistributionPoints = []string{"http://crl.example/1", "http://crl.example/2"}
		t.PolicyIdentifiers = []asn1.ObjectIdentifier{{2, 23, 140, 1, 2, 1}}
	})
	limited := make509("limited", nil, rsaKey, func(t *x509.Certificate) {
		ca(t)
		t.PermittedDNSDomains = []string{"example"}
		t.SignatureAlgorithm = x509.SHA512WithRSAPSS
	})
	all = append(all, named, extra, limited, odd)
	for _, n := range all {
		parse(n.c.Raw)
	}
	parse(append(append([]byte{}, root.c.Raw...), 0))
	parse(nil)

	encode := func(n *node) (string, string) {
		der, err := x509.MarshalPKCS8PrivateKey(n.key)
		check(err)
		return block("CERTIFICATE", n.c.Raw), block("PRIVATE KEY", der)
	}
	cert, key := encode(root)
	rsaCert, rsaPEM := encode(rsaRoot)
	edCert, edPEM := encode(edRoot)
	pair(cert, key)
	pair(rsaCert, rsaPEM)
	pair(rsaCert, block("RSA PRIVATE KEY", x509.MarshalPKCS1PrivateKey(rsaKey)))
	pair(edCert, edPEM)
	pair(cert+edCert, key)
	pair(edCert, key)
	pair(rsaCert, edPEM)
	_, otherKey := encode(same)
	pair(cert, otherKey)
	pair(key, cert)
	pair("", key)
	pair(cert, "")
	pair(cert, cert)
	pair(cert, block("A", nil)+block("B C", nil))
	pair(block("A", nil)+block("B C", nil), key)
	pair(block("A", nil), key)
	pair(block("CERTIFICATE", []byte("x")), key)
	pair(cert, block("EC PRIVATE KEY", []byte("x")))
	pair(cert, block("PRIVATE KEY", []byte{0x30, 0}))
	pair(cert+key, cert+key)

	if len(os.Args) < 2 {
		return
	}
	count, err := strconv.Atoi(os.Args[1])
	check(err)
	sum := sha256.Sum256([]byte("certificates"))
	random := mathrand.New(mathrand.NewSource(int64(sum[0])))
	for range count {
		der := append([]byte{}, all[random.Intn(len(all))].c.Raw...)
		for range 1 + random.Intn(3) {
			der[random.Intn(len(der))] = byte(random.Intn(256))
		}
		parse(der)
	}
}
