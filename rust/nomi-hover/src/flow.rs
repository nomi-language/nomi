//! The hovers of the words that branch, leave, assert and declare a test, with
//! the types that the checker gave them: `if: Bool -> Int`.

use nomi_check::arena::TypeId;
use nomi_check::elaborate::Within;
use nomi_check::known::Item;
use nomi_check::print::spelled;
use nomi_syntax::ast::*;
use nomi_syntax::shape::cast;
use nomi_syntax::token::Pos;

use crate::pipes::outcome;
use crate::site::Site;
use crate::{add, fence, At};

/// The hover of the word at the site's place, when a node starts with it or
/// has it.
pub(crate) fn hover(site: &Site) -> Option<String> {
    (0..site.path.len()).rev().find_map(|i| of_node(site, i))
}

fn arrow(word: &str, input: &str, output: &str) -> String {
    fence(&format!("{word}: {input} -> {output}"))
}

/// The type of the value that a pipe passes to the stage `i`.
fn piped(site: &Site, i: usize) -> Option<TypeId> {
    let pipe = cast::<Binary>(site.path[i.checked_sub(1)?].shape)?;
    let is_stage = pipe.op.0 == "|>" && pipe.right.head.id == site.path[i].head.id;
    is_stage.then(|| site.value(pipe.left.head.id)).flatten()
}

fn of_node(site: &Site, i: usize) -> Option<String> {
    let around = site.path[i];
    let (id, of, here) = (around.head.id, around.shape, site.at.pos);
    let starts = around.head.pos == here;
    let text = |ty: Option<TypeId>, or: &str| ty.map_or(or.to_string(), |x| site.text(x));
    let output = || text(site.value(id), "T");
    if let Some(x) = cast::<If>(of).filter(|_| starts) {
        // An `else if` is a part of the `if` above it, which has the value.
        let is_link = |j: usize| {
            let above = j.checked_sub(1).map(|x| site.path[x])?;
            let next = cast::<If>(above.shape)?.otherwise.as_ref()?;
            (next.head.id == site.path[j].head.id).then_some(above.head.id)
        };
        let mut own = i;
        while site.value(site.path[own].head.id).is_none() && is_link(own).is_some() {
            own -= 1;
        }
        let output = || text(site.value(site.path[own].head.id), "T");
        let matched = x.cond_pattern.as_ref().and(x.cond.as_ref());
        return Some(match matched {
            Some(value) => {
                arrow("if", &text(site.value(value.head.id), "value"), &output())
                    + "\n\nMatches the input value against the condition pattern. On mismatch, \
                       runs `else`. Without `else`, the `if` is a statement, and its branch is \
                       `Unit` or leaves."
            }
            None => {
                arrow("if", "Bool", &output())
                    + "\n\nBranches on a `Bool`. With `else`, both branches must produce \
                       compatible values. Without `else`, the `if` is a statement, and its \
                       branch is `Unit` or leaves."
            }
        });
    }
    if let Some(x) = cast::<Case>(of).filter(|_| starts) {
        let value = x.value.as_ref().and_then(|x| site.value(x.head.id));
        let value = value.or_else(|| piped(site, i));
        return Some(match value {
            Some(ty) => {
                arrow("case", &site.text(ty), &output())
                    + "\n\nMatches the input value against patterns. Branch bodies must produce \
                       compatible values."
            }
            None => {
                arrow("case", "patterns", &output())
                    + "\n\nChecks branch guards in order. Branch bodies must produce compatible \
                       values."
            }
        });
    }
    if of.name() == "Then" && starts {
        return Some(
            arrow(
                "then",
                &text(piped(site, i), "value"),
                &stage_output(site, i),
            ) + "\n\nApplies the lambda to the piped value. Its body ends at the next `|>`; \
                   braces keep a pipe inside it.",
        );
    }
    if of.name() == "Tap" && starts {
        return Some(
            arrow(
                "tap",
                &text(piped(site, i), "value"),
                &stage_output(site, i),
            ) + "\n\nRuns the lambda on the piped value for its effect, then passes the value \
                   on unchanged. The lambda returns `Unit`. Its body ends at the next `|>`; \
                   braces keep a pipe inside it.",
        );
    }
    if cast::<TryOp>(of).filter(|_| starts).is_some() {
        return tried(site, id);
    }
    if cast::<Unwrap>(of).filter(|_| starts).is_some() {
        let musts = &site.at.program.elaboration.musts;
        let ty = musts.get(&(site.at.file, id))?.ty;
        let shown = site.text(ty);
        return Some(match outcome(site, ty) {
            Some((success, failure)) => {
                arrow("must", &shown, &success) + &format!("\n\nOn `{failure}`, the program stops.")
            }
            None => arrow("must", &shown, &shown),
        });
    }
    if let Some(x) = cast::<Ascription>(of) {
        let line = site.at.sources[site.at.file].line(here.line)?;
        let is_word = line.get(here.col as usize - 1..)?.starts_with("as ");
        return is_word.then(|| fence(&format!("as: {}", spelled(&x.ty))));
    }
    if let Some(x) = cast::<Assertion>(of).filter(|_| starts) {
        let word = if x.refute { "refute" } else { "assert" };
        return asserted(site, i, word);
    }
    if cast::<PatternDestructure>(of).is_some_and(|x| x.assert_pos == here) {
        let step = site
            .at
            .program
            .elaboration
            .assertions
            .get(&(site.at.file, id))?;
        let ty = site.text(step.ty);
        let unwinds = unwinds(site, step.within);
        return Some(
            arrow("assert", &ty, "Unit")
                + &format!(
                    "\n\nMatches the value against the left-hand pattern. On mismatch, returns \
                     `AssertionFailure`{unwinds}."
                ),
        );
    }
    if of.name() == "Subtests" && starts {
        let rows = site.at.program.elaboration.rows.get(&(site.at.file, id))?;
        let within = site
            .at
            .program
            .elaboration
            .assertions
            .get(&(site.at.file, id));
        let unwinds = within.map_or(String::new(), |x| unwinds(site, x.within));
        return Some(format!(
            "{}\n\nRuns the body once for each row, a `{}`, in order. A failed assertion ends its \
             row and the next row runs. After the last row, if any row failed, returns \
             `AssertionFailure` listing each failing row{unwinds}.",
            arrow("subtests", &site.text(rows.ty), "Unit"),
            site.text(rows.row)
        ));
    }
    if let Some(x) = cast::<TestDecl>(of) {
        return test(site, i, x, starts);
    }
    implements(site, i)
}

/// The type of the whole pipe that the stage `i` ends.
fn stage_output(site: &Site, i: usize) -> String {
    let pipe = i
        .checked_sub(1)
        .and_then(|x| site.value(site.path[x].head.id));
    pipe.map_or("T".to_string(), |x| site.text(x))
}

fn unwinds(site: &Site, within: Within) -> String {
    let within = site.within(within);
    within.map_or(String::new(), |x| format!(" and unwinds to `{x}`"))
}

fn tried(site: &Site, id: NodeId) -> Option<String> {
    let step = site.at.program.elaboration.tries.get(&(site.at.file, id))?;
    let shown = site.text(step.ty);
    let within = site.within(step.within);
    let mut out = match (outcome(site, step.ty), within) {
        (Some((success, failure)), Some(within)) => {
            arrow("try", &shown, &success) + &format!("\n\nOn `{failure}`, unwinds to `{within}`.")
        }
        (Some((success, failure)), None) => {
            arrow("try", &shown, &success) + &format!("\n\nOn `{failure}`.")
        }
        (None, Some(within)) => {
            arrow("try", &shown, &shown) + &format!("\n\nUnwinds to `{within}`.")
        }
        (None, None) => arrow("try", &shown, &shown),
    };
    if let Some(converts) = &step.converts {
        let to = site.text(converts.receiver);
        let from = converts
            .args
            .first()
            .map_or(String::new(), |x| site.text(*x));
        add(
            &mut out,
            &format!(
                "Converts the error with `impl From<{from}> for {to}`: returns \
                 `Err({to}.from(e))`."
            ),
        );
    }
    Some(out)
}

fn asserted(site: &Site, i: usize, word: &str) -> Option<String> {
    let id = site.path[i].head.id;
    let step = site
        .at
        .program
        .elaboration
        .assertions
        .get(&(site.at.file, id))?;
    let (requires, failure, output) = requirement(site, step.ty, word == "refute");
    let output = site.value(id).map_or(output, |x| site.text(x));
    Some(format!(
        "{}\n\nRequires {requires}. On `{failure}`, returns `AssertionFailure`{}.",
        arrow(word, &site.text(step.ty), &output),
        unwinds(site, step.within)
    ))
}

/// The hover of the name of `testing.check` at `pos`, in a call of it.
pub(crate) fn checked(at: At, pos: Pos) -> Option<String> {
    let site = Site::new(at);
    let assertions = &at.program.elaboration.assertions;
    let mut around = site.path.iter().rev();
    let (id, step) = around.find_map(|x| {
        let name = match &cast::<Call>(x.shape)?.func.kind {
            NodeKind::FieldAccess(x) => x.field.head.pos,
            _ => cast::<Call>(x.shape)?.func.head.pos,
        };
        let step = assertions.get(&(at.file, x.head.id))?;
        (name == pos).then_some((x.head.id, step))
    })?;
    let (requires, failure, _) = requirement(&site, step.ty, false);
    let head = arrow("check", &site.text(step.ty), &site.text(site.value(id)?));
    Some(format!(
        "{head}\n\nRequires {requires}. On `{failure}`, returns `Result.Err(AssertionFailure)`."
    ))
}

/// What an assertion on a value of the type `ty` requires, what fails it, and
/// what it answers.
fn requirement(site: &Site, ty: TypeId, refutes: bool) -> (String, String, String) {
    if site.args(ty, Item::Bool).is_some() {
        let (requires, failure) = if refutes {
            ("False", "True")
        } else {
            ("True", "False")
        };
        (
            format!("`{requires}`"),
            failure.to_string(),
            "Bool".to_string(),
        )
    } else if let Some([ok, err]) = site.args(ty, Item::Result) {
        let (ok, err) = (site.text(*ok), site.text(*err));
        match refutes {
            true => ("`Err(_)`".to_string(), format!("Ok: {ok}"), err),
            false => ("`Ok(_)`".to_string(), format!("Err: {err}"), ok),
        }
    } else if let Some([some]) = site.args(ty, Item::Option) {
        let some = site.text(*some);
        match refutes {
            true => (
                "`None`".to_string(),
                format!("Some: {some}"),
                "Unit".to_string(),
            ),
            false => ("`Some(_)`".to_string(), "None".to_string(), some),
        }
    } else {
        let failure = "Assertable.failure(...) returns Some".to_string();
        let requires = "`Assertable.failure(...)` to return `None`".to_string();
        (requires, failure, "Unit".to_string())
    }
}

/// The type of what a group's `setup` gives its tests.
fn setup_type(site: &Site, of: &TestDecl) -> Option<TypeId> {
    let setup = of.setup.as_ref()?;
    let ty = site.value(setup.head.id)?;
    match site.args(ty, Item::Result) {
        Some([ok, _]) => Some(*ok),
        _ => Some(ty),
    }
}

fn test(site: &Site, i: usize, of: &TestDecl, starts: bool) -> Option<String> {
    let unit = || "Unit".to_string();
    let outer = site.path[..i].iter().rev();
    let mut outer = outer.filter_map(|x| cast::<TestDecl>(x.shape));
    let given = outer.find_map(|x| setup_type(site, x));
    let given = given.map_or_else(unit, |x| site.text(x));
    let own = setup_type(site, of).map_or_else(unit, |x| site.text(x));
    let name = &of.name;
    if of.setup.is_some() && of.setup_pos == site.at.pos {
        return Some(format!(
            "{}\n\nRuns before each test in `group {name:?}`, after the group's boot. A test \
             binds the returned value with a pattern after its name.",
            arrow("setup", &given, &own)
        ));
    }
    if !starts {
        return None;
    }
    if of.group {
        let setup = match of.setup {
            Some(_) => {
                " Its setup runs before each test and returns the value a test's pattern binds."
            }
            None => "",
        };
        let head = arrow("group", &given, &own);
        return Some(format!(
            "{head}\n\nGroups tests under `group {name:?}`.{setup}"
        ));
    }
    let binds = match of.context_pattern {
        Some(_) => "Binds its group's setup value through its pattern.",
        None => "Does not bind a setup value.",
    };
    Some(format!(
        "{}\n\nRuns only under `nomi test` as `test {name:?}`. {binds} Assertions unwind to this \
         test.",
        arrow(
            "test",
            if of.context_pattern.is_some() {
                &given
            } else {
                "Unit"
            },
            "Unit"
        )
    ))
}

/// The `impl` of a block.
fn implements(site: &Site, i: usize) -> Option<String> {
    let around = site.path[i];
    let of = cast::<ImplBlock>(around.shape)?;
    if around.head.pos != site.at.pos {
        return None;
    }
    let interface = of.interface.as_deref().map(spelled)?;
    let receiver = of.receiver.as_deref().map(spelled)?;
    let params = crate::signature::type_params(&of.generics);
    let wheres = crate::signature::wheres(&of.where_clauses);
    let head = fence(&format!("impl{params} {interface} for {receiver}{wheres}"));
    Some(format!(
        "{head}\n\nImplements `{interface}` for `{receiver}`. Manual interface implementations \
         use this block form."
    ))
}

/// Whether a place is where a declaration has a word.
pub(crate) fn is_at(pos: Pos, here: Pos) -> bool {
    pos.col != 0 && pos == here
}
