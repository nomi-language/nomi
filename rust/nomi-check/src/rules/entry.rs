//! What a program is started with.
//!
//! A file with a `fn main` is an entry, and only an entry has a `fn boot`,
//! which makes the program's app from a `Startup`. A program is given its
//! `Startup`, so only tests make one, and only they call a `boot`.

use nomi_syntax::ast::{AttachedTest, FuncDef, Node, NodeId, NodeKind, Param, TestDecl};
use nomi_syntax::shape::{walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::diagnostic::Diagnostic;
use crate::diagnostic::Problem;
use crate::known::Item;
use crate::program::{DeclKind, Meaning, Means, Program, Shape};
use crate::source::Extent;
use crate::types::TypeKind;

use super::{At, Rules, Site};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misstart {
    /// A `fn boot` in a file without a `fn main`.
    BootElsewhere,
    /// One that does not take a `Startup`.
    BootTakes,
    BootReturns,
    MainTakes,
    MainReturns,
    /// `Startup.new` outside a test.
    StartupMade,
    /// A `boot` that something but a test calls.
    BootCalled,
}

impl Misstart {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Misstart::BootReturns => "boot-result",
            Misstart::StartupMade => "startup-new-outside-test",
            _ => "",
        }
    }

    pub(crate) fn message(&self) -> &'static str {
        match self {
            Misstart::BootElsewhere => {
                "`boot` belongs in an entry file, one that defines `fn main`; a `group` names an \
                 entry's boot with `boot entry.boot(Startup.new())`"
            }
            Misstart::BootTakes => {
                "boot takes `startup: Startup` and returns the application struct in a Result: \
                 `fn boot(startup: Startup) -> Result<App, E>`"
            }
            Misstart::BootReturns => {
                "boot must return `Result<App, E>`: the application struct, or the error that \
                 stops the program"
            }
            Misstart::MainTakes => "`main` takes no parameters",
            Misstart::MainReturns => "`main` must return `Unit` or `Result<Unit, E>`",
            Misstart::StartupMade => {
                "`Startup.new` builds a test's startup; a program receives its `Startup` in \
                 `boot`"
            }
            Misstart::BootCalled => {
                "entry-point boot cannot be called or captured as an ordinary function; a \
                 `group` calls it on its `boot` line, and a test may call it to check the Result \
                 it returns"
            }
        }
    }
}

/// Where the last thing written of `param` ends.
fn param_end(param: &Param) -> Pos {
    let default = param.default.as_deref().map(|x| x.head.span.end);
    let annotation = param.type_annotation.as_deref().map(|x| x.head.span.end);
    let pattern = param.destructure.as_deref().map(|x| x.head.span.end);
    let written = default.or(annotation).or(pattern);
    written.unwrap_or(param.pos.right(param.name.len()))
}

/// The function `name` among a file's declarations.
fn function_of<'a>(tree: &'a [Node], name: &str) -> Option<(&'a Node, &'a FuncDef)> {
    tree.iter().find_map(|node| match &node.kind {
        NodeKind::FuncDef(x) if &*x.name == name => Some((node, &**x)),
        _ => None,
    })
}

/// Whether the function `decl` is the `boot` of an entry, whose file is
/// `tree`.
pub(crate) fn is_entry_boot(program: &Program, tree: &[Node], decl: DeclId) -> bool {
    let of = &program.decls[decl];
    let named = program.text(of.name) == "boot" && of.kind == DeclKind::Function;
    named && of.holder.is_none() && function_of(tree, "main").is_some()
}

/// The `boot` of an entry.
pub(super) struct Boot {
    pub decl: DeclId,
    pub pos: Pos,
    /// The struct it gives, which is the program's application.
    pub app: Option<DeclId>,
    /// What is wrong with its signature.
    wrong: Option<(Extent, Misstart)>,
}

impl<'a> Rules<'_, 'a> {
    pub(super) fn starts(&mut self) {
        let tree = self.tree();
        let main = function_of(tree, "main");
        if let Some((node, boot)) = function_of(tree, "boot") {
            let found = match (main, self.boot(self.file, node, boot)) {
                (None, _) => Some((node.head.pos.into(), Misstart::BootElsewhere)),
                (Some(_), boot) => boot.and_then(|x| x.wrong),
            };
            if let Some((pos, what)) = found {
                let help = (what == Misstart::BootReturns).then(|| self.boot_returns(node));
                let found = Diagnostic::new(self.file, pos, Problem::Misstart(what));
                let found = found.helped(help, None);
                self.declared.program.diagnostics.push(found);
            }
        }
        if let Some((node, main)) = main {
            if let Some((first, last)) = main.params.first().zip(main.params.last()) {
                let start = first.pos;
                let end = param_end(last);
                self.report(
                    Extent { start, end },
                    Problem::Misstart(Misstart::MainTakes),
                );
            }
            let program = self.program();
            let unit = |ty: TypeId| match program.types.kind(ty) {
                TypeKind::Named(decl, _) => program.known.is(*decl, Item::Unit),
                kind => matches!(kind, TypeKind::Unknown),
            };
            let returns = self.returns(node.head.id);
            let fits = returns.is_none_or(|x| unit(self.of_result(x).unwrap_or(x)));
            if let Some(ty) = main.return_type_expr.as_deref().filter(|_| !fits) {
                self.report(&ty.head, Problem::Misstart(Misstart::MainReturns));
            }
        }
        self.test_only();
    }

    /// How the `boot` at `node` says what it returns.
    fn boot_returns(&self, node: &Node) -> String {
        let app = self.returns(node.head.id);
        let app = app.map(|x| self.of_result(x).unwrap_or(x));
        let app = app.filter(|&x| self.is_app(x));
        let app = app.map_or("App".into(), |x| self.program().display(x));
        format!(
            "declare `-> Result<{app}, String>`, or another error type, and wrap the value boot \
             returns in `Ok(...)`"
        )
    }

    fn returns(&self, node: NodeId) -> Option<TypeId> {
        let decl = self.declared.program.by_node.get(&(self.file, node))?;
        let Meaning::Function(of) = self.program().meaning(*decl) else {
            return None;
        };
        self.program().types.as_func(of.ty).map(|x| x.ret)
    }

    /// `T` of a `Result<T, E>`.
    fn of_result(&self, ty: TypeId) -> Option<TypeId> {
        let (decl, args) = self.program().types.as_named(ty)?;
        let is = self.program().known.is(decl, Item::Result);
        args.first().copied().filter(|_| is)
    }

    /// The `boot` that this file runs under, when the file is an entry.
    pub(super) fn entry_boot(&self) -> Option<Boot> {
        let tree = self.tree();
        function_of(tree, "main")?;
        if let Some((node, boot)) = function_of(tree, "boot") {
            return self.boot(self.file, node, boot);
        }
        let sources = self.declared.sources;
        let file = sources.session_boot().filter(|&x| x != self.file)?;
        let (node, boot) = function_of(&sources[file].tree, "boot")?;
        self.boot(file, node, boot)
    }

    /// The type of the value that the `boot` `decl` makes.
    pub(super) fn booted(&self, decl: DeclId) -> Option<TypeId> {
        let Meaning::Function(of) = self.program().meaning(decl) else {
            return None;
        };
        let ret = self.program().types.as_func(of.ty)?.ret;
        let app = self.of_result(ret).unwrap_or(ret);
        self.is_app(app).then_some(app)
    }

    fn is_app(&self, ty: TypeId) -> bool {
        let program = self.program();
        match program.types.kind(ty) {
            TypeKind::Record(_) => true,
            TypeKind::Named(decl, _) => {
                let of = program.type_decl(*decl).map(|x| &x.shape);
                matches!(of, Some(Shape::Struct { .. }))
            }
            _ => false,
        }
    }

    fn boot(&self, file: FileId, node: &Node, x: &FuncDef) -> Option<Boot> {
        let program = self.program();
        let decl = *self.declared.program.by_node.get(&(file, node.head.id))?;
        let Meaning::Function(of) = program.meaning(decl) else {
            return None;
        };
        let of = program.types.as_func(of.ty)?;
        let pos = node.head.pos;
        let mut boot = Boot {
            decl,
            pos,
            app: None,
            wrong: None,
        };
        let takes = match (&of.params[..], &x.params[..]) {
            (&[ty], [param]) => program.is_item(ty, Item::Startup) && param.default.is_none(),
            _ => false,
        };
        if !takes || !x.type_params.is_empty() {
            boot.wrong = Some((pos.into(), Misstart::BootTakes));
            return Some(boot);
        }
        // One that gives the struct bare still says what the program reads.
        let app = self.booted(decl);
        let named = app.and_then(|x| program.types.as_named(x));
        boot.app = named.filter(|x| x.1.is_empty()).map(|x| x.0);
        if app.is_none() || self.of_result(of.ret).is_none() {
            let at = x
                .return_type_expr
                .as_ref()
                .map_or(pos.into(), |x| (&x.head).into());
            boot.wrong = Some((at, Misstart::BootReturns));
        }
        Some(boot)
    }

    /// Reports the uses outside tests of what is for tests.
    fn test_only(&mut self) {
        if &*self.declared.sources[self.file].package == "std" {
            return;
        }
        let mut called = Vec::new();
        let mut named = Vec::new();
        self.every(&mut |at| {
            let mut inside = |head, shape| {
                let site = Site::of(At::new(head, shape));
                called.extend(site.and_then(|x| At::node(&x.call.func).name_pos()));
                true
            };
            if let Some(test) = at.cast::<TestDecl>() {
                for part in [&test.boot, &test.setup].into_iter().flatten() {
                    walk(part.view(), &mut inside);
                }
                if let Some(body) = &test.body {
                    walk(body.view(), &mut inside);
                }
            } else if let Some(test) = at.cast::<AttachedTest>() {
                walk(test.body.view(), &mut inside);
            }
            named.extend(at.name_pos());
        });
        // A name after a dot is a name of its own too.
        named.sort();
        named.dedup();
        for pos in named {
            let Some(Means::Decl(decl)) = self.means(pos).filter(|_| !called.contains(&pos)) else {
                continue;
            };
            let program = self.program();
            let tree = &self.declared.sources[program.decls[decl].file].tree;
            let what = if program.std_function(decl) == Some((Item::Startup, "new")) {
                Misstart::StartupMade
            } else if is_entry_boot(program, tree, decl) {
                Misstart::BootCalled
            } else {
                continue;
            };
            self.report(pos, Problem::Misstart(what));
        }
    }
}
