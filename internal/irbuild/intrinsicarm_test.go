package irbuild

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/std"
)

// TestStdIntrinsicOwners_EveryFunctionHasItsArm holds stdIntrinsicOwners to
// std's declarations: each owner's module declares an inherent block for
// it, each member an entry names is a function of one, and every function
// of an owner whose arm lowers all of them is one its arm's table lists
// (taskFuncs), since the arm panics on any other.
func TestStdIntrinsicOwners_EveryFunctionHasItsArm(t *testing.T) {
	lib := std.Load()
	for _, o := range stdIntrinsicOwners {
		nodes := lib.Nodes[strings.TrimPrefix(o.owner.Module, "std/")]
		// hostFns are the ones an arm lowers: a function std writes in
		// Nomi takes the ordinary route (intrinsicArm), so the arm's table
		// owes it no row.
		var fns, hostFns []string
		for _, n := range nodes {
			impl, isImpl := n.(*ast.ImplBlock)
			if !isImpl || impl.Interface != nil || analysis.TypeExprBaseName(impl.Receiver) != o.owner.Name {
				continue
			}
			for _, item := range impl.Items {
				switch fn := item.(type) {
				case *ast.ExternFunc:
					fns = append(fns, fn.Name)
					hostFns = append(hostFns, fn.Name)
				case *ast.FuncDef:
					fns = append(fns, fn.Name)
				}
			}
		}
		if len(fns) == 0 {
			t.Errorf("%s declares no inherent function of %s, so its arm lowers nothing", o.owner.Module, o.owner.Name)
			continue
		}
		for _, m := range o.members {
			if !slices.Contains(fns, m) {
				t.Errorf("%s declares no %s.%s, which stdIntrinsicOwners lists", o.owner.Module, o.owner.Name, m)
			}
		}
		if o.members != nil {
			continue
		}
		for _, name := range hostFns {
			switch o.arm {
			case armTask:
				if _, ok := taskFuncs[name]; !ok {
					t.Errorf("taskCall lowers every function of Task, and taskFuncs has no row for Task.%s", name)
				}
			default:
				t.Errorf("stdIntrinsicOwners gives %s's arm every function of %s, and that arm lowers only the ones it names", o.owner.Name, o.owner.Name)
			}
		}
	}
}

// A program's own type named as an intrinsic owner is called as written:
// the arm is the one the call's record names, and this record names the
// program's function.
func TestIntrinsicArm_AProgramsTypeOfAnIntrinsicOwnersName(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
struct Task
  name: String

  fn await(c: Task, text: String) -> String
    "${c.name}: ${text}"
  end
  fn spawn(n: Int) -> Task
    Task{name: "c${n}"}
  end
end
fn main()
  c = Task.spawn(3)
  io.print(Task.await(c, "hi"))
end`, "c3: hi\n")
}

// An intrinsic owner imported under another name reaches its arm: the
// record names std's function whatever the owner is spelled.
func TestIntrinsicArm_AnOwnerImportedUnderAnotherName(t *testing.T) {
	verifyLambdaProgram(t, `import
  std::io
  std::tasks.{Task as T}
end
fn main()
  n = concurrent scope
    t = T.spawn(scope, fn -> 7)
    T.await(t)
  end
  io.print(n)
end`, "7\n")
}
