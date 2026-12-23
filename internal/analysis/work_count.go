package analysis

import (
	"sync"
	"sync/atomic"
)

// countingBodyChecks turns on bodyChecks, which records each file whose
// bodies CheckTypes walks, once per walk. Only a test counts: it holds an
// edit's recheck to the files the edit can change
// (TestEditWorkStaysFlatAsAProjectGrows).
var (
	countingBodyChecks atomic.Bool
	bodyChecksMu       sync.Mutex
	bodyChecks         []*FileAnalysis
)

// noteBodyCheck records that CheckTypes walks fa's bodies, when counting
// is on.
func noteBodyCheck(fa *FileAnalysis) {
	if !countingBodyChecks.Load() {
		return
	}
	bodyChecksMu.Lock()
	bodyChecks = append(bodyChecks, fa)
	bodyChecksMu.Unlock()
}

// countingProgramWork turns on programWork, which counts each visit a
// program-wide pass makes to a project file, or to an impl a project file
// declares: the visits noteStdlibWork sees whose file is not the
// stdlib's. Only a test counts.
var (
	countingProgramWork atomic.Bool
	programWork         atomic.Int64
	// recordingScans counts the recordings mergeRecordings and
	// buildProjectImplIndex look up to drop duplicates.
	recordingScans atomic.Int64
)

// noteRecordingCompares counts n recordings looked up to drop duplicates,
// when counting is on.
func noteRecordingCompares(n int) {
	if countingProgramWork.Load() {
		recordingScans.Add(int64(n))
	}
}

// noteProgramWork counts a visit to the file with module key or path key,
// or to an impl it declares, when counting is on and the file is not the
// stdlib's.
func noteProgramWork(key string) {
	if countingProgramWork.Load() && !IsStdlibKey(key) {
		programWork.Add(1)
	}
}

// countingDiskReads turns on diskReads, which records the path of each
// project file readProjectFile reads from disk rather than answering from
// what it read before. Only a test counts.
var (
	countingDiskReads atomic.Bool
	diskReadsMu       sync.Mutex
	diskReads         []string
)

// noteDiskRead records that readProjectFile reads path, when counting is on.
func noteDiskRead(path string) {
	if !countingDiskReads.Load() {
		return
	}
	diskReadsMu.Lock()
	diskReads = append(diskReads, path)
	diskReadsMu.Unlock()
}

// countingImportsWalks turns on importsWalks, which counts the files whose
// nodes importsOf walks. Only a test counts.
var (
	countingImportsWalks atomic.Bool
	importsWalks         atomic.Int64
)

// noteImportsWalk counts one file's nodes walked for imports, when
// counting is on.
func noteImportsWalk() {
	if countingImportsWalks.Load() {
		importsWalks.Add(1)
	}
}

// countingStdFuncSearches turns on stdFuncSearches, which counts the
// searches StdFuncOf makes of the std files a program reaches, one per
// declaration it has no answer for yet. Only a test counts.
var (
	countingStdFuncSearches atomic.Bool
	stdFuncSearches         atomic.Int64
)

// noteStdFuncSearch counts one search of a program's std files, when
// counting is on.
func noteStdFuncSearch() {
	if countingStdFuncSearches.Load() {
		stdFuncSearches.Add(1)
	}
}

// countingDirectoryListings turns on directoryListings, which counts the
// directories resolution lists: on disk (DiskDirectory), from the loader
// (listDirectory) and from std's modules (stdDirectoryOf). Only a test
// counts (TestFilePath_AnImportListsNothingBelowItsName).
var (
	countingDirectoryListings atomic.Bool
	directoryListings         atomic.Int64
)

// noteDirectoryListing counts one directory listed, when counting is on.
func noteDirectoryListing() {
	if countingDirectoryListings.Load() {
		directoryListings.Add(1)
	}
}
