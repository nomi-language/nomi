package completion

// cursorMark marks the cursor in a test's source, as the language
// server's completion tests mark it. It is not `|`, which Nomi uses for
// lambdas and pipes.
const cursorMark = "‸"
