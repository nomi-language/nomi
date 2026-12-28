//! The checker's tables as the rows Go exports.

use nomi_check::arena::{DeclId, FileId, ScopeId};
use nomi_check::program::{Binding, DeclKind, Program, Target};
use nomi_check::source::Sources;
use nomi_syntax::ast::Visibility;
use nomi_syntax::token::Pos;

pub struct Writer<'a> {
    sources: &'a Sources,
    program: &'a Program,
    /// Where each line of each file starts.
    lines: Vec<(FileId, Vec<usize>)>,
}

/// Go's name for a kind of symbol.
fn symbol_kind(kind: DeclKind) -> &'static str {
    match kind {
        DeclKind::Struct => "SymbolStruct",
        DeclKind::Enum => "SymbolEnum",
        DeclKind::Variant => "SymbolEnumVariant",
        DeclKind::Distinct | DeclKind::HostType => "SymbolType",
        DeclKind::Alias => "SymbolTypeAlias",
        DeclKind::Interface => "SymbolInterface",
        DeclKind::Member => "SymbolInterfaceMethod",
        DeclKind::Function | DeclKind::HostFunction => "SymbolFunction",
        DeclKind::Once => "SymbolOnce",
    }
}

fn visibility(of: Visibility) -> &'static str {
    match of {
        Visibility::Public => "public",
        Visibility::Internal => "internal",
        Visibility::Private => "private",
    }
}

impl<'a> Writer<'a> {
    pub fn new(sources: &'a Sources, program: &'a Program) -> Self {
        let starts = |file: FileId| {
            let text = sources[file].text.as_bytes();
            let ends = text.iter().enumerate().filter(|(_, &b)| b == b'\n');
            let starts = std::iter::once(0).chain(ends.map(|(i, _)| i + 1));
            (file, starts.collect())
        };
        Writer {
            sources,
            program,
            lines: sources.ids().map(starts).collect(),
        }
    }

    /// `std/option.nomi:1850-1856`: a position and the name that starts
    /// there.
    pub fn position(&self, file: FileId, pos: Pos) -> String {
        let source = &self.sources[file];
        let name = format!("{}.nomi", source.module);
        let lines = self.lines.iter().find(|x| x.0 == file).map(|x| &x.1);
        let line = lines.and_then(|x| x.get((pos.line as usize).checked_sub(1)?));
        let Some(line) = line else {
            return name;
        };
        let start = line + pos.col as usize - 1;
        let text = &source.text.as_bytes()[start..];
        let word = |b: &&u8| b.is_ascii_alphanumeric() || **b == b'_';
        let mut len = text.iter().take_while(word).count();
        if len > 0 && text.get(len) == Some(&b'?') {
            len += 1;
        }
        format!("{name}:{start}-{}", start + len)
    }

    fn at(&self, decl: DeclId) -> String {
        let decl = &self.program.decls[decl];
        self.position(decl.file, decl.pos)
    }

    fn name_row(&self, file: Option<FileId>, name: &str, binding: &Binding) -> String {
        let (kind, means, at) = match binding.target {
            Target::Decl(decl) => {
                let of = &self.program.decls[decl];
                let kind = symbol_kind(of.kind);
                (kind, self.program.text(of.name), self.at(decl))
            }
            Target::Module(module) => {
                // Go places an import's module in the file that imports it,
                // and one reached by a path below the import in its own.
                let home = if name.contains("::") {
                    Some(module)
                } else {
                    file
                };
                let home = home.map_or(String::new(), |x| self.position(x, Pos::default()));
                ("SymbolModule", name, home)
            }
            Target::Unresolved => ("unresolved", name, String::new()),
        };
        let file = file.map_or(String::new(), |file| {
            format!("\"file\":\"{}.nomi\",", self.sources[file].module)
        });
        format!(
            "{{\"row\":\"name\",{file}\"name\":\"{name}\",\"means\":{{\"kind\":\"{kind}\",\
             \"name\":\"{means}\",\"at\":\"{at}\"}},\"visibility\":\"{}\"}}",
            visibility(binding.visibility)
        )
    }

    fn scope(&self, file: Option<FileId>, scope: ScopeId) -> Vec<String> {
        let names = self.program.scopes[scope].names.iter();
        let rows = names.map(|(&name, x)| self.name_row(file, self.program.text(name), x));
        rows.collect()
    }

    /// A row for each name of a file's own scope.
    pub fn names(&self, file: FileId) -> Vec<String> {
        self.scope(Some(file), self.program.files[file].scope)
    }

    pub fn prelude(&self) -> Vec<String> {
        let prelude = self.program.prelude;
        prelude.map_or(Vec::new(), |scope| self.scope(None, scope))
    }
}
