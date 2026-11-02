# minio

Tests of [`lib/storage/s3`](../s3) against a real S3-protocol server.

`nomi test lib/storage/minio` starts `minio server` on a free port over a
temporary directory, creates a bucket with a signed request, and runs
std/storage_testing's conformance suite, a presigned GET and PUT fetched
with no credentials, and an object read with none from a bucket whose
policy makes it public. It needs `minio` on `PATH`; `TestLibModules` skips
it otherwise. It is a project of its own because a Nomi test cannot skip
itself.

`real.nomi` runs the same checks, but the public bucket, against any
bucket the environment names:

```
NOMI_S3_TEST_ENDPOINT=https://nyc3.digitaloceanspaces.com \
NOMI_S3_TEST_BUCKET=my-test-bucket \
NOMI_S3_TEST_ACCESS_KEY=... NOMI_S3_TEST_SECRET_KEY=... \
nomi run lib/storage/minio/real.nomi
```

`NOMI_S3_TEST_REGION` sets the region, `us-east-1` unless given.
