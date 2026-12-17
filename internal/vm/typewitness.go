package vm

import (
	"sync"

	"github.com/nomi-language/nomi/rt"
)

// A `Type<T>` witness is `rt.Type[any]` over T's `*rt.TypeID`. Its ADDRESS is the
// identity (rt/typewitness.go), so one name has one TypeID for the life of the
// process: the producer names a type by its declaration's qualified runtime
// name (`domain.Token`), and a primitive shares rt's canonical identity.
var typeIDs sync.Map // string -> *rt.TypeID

var primitiveTypeIDs = map[string]*rt.TypeID{
	"Int": &rt.TIDInt, "Float": &rt.TIDFloat, "String": &rt.TIDString, "Bool": &rt.TIDBool,
}

// typeID is the process-wide identity of the type named name.
func typeID(name string) *rt.TypeID {
	if tid, ok := primitiveTypeIDs[name]; ok {
		return tid
	}
	if tid, ok := typeIDs.Load(name); ok {
		return tid.(*rt.TypeID)
	}
	tid, _ := typeIDs.LoadOrStore(name, &rt.TypeID{Nomi: name})
	return tid.(*rt.TypeID)
}

// typeWitness is the `Type<T>` value for the type named name.
func typeWitness(name string) rt.Type[any] { return rt.Type[any]{TID: typeID(name)} }
