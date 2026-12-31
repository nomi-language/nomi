//! Patterns.

use nomi_syntax::ast::ListPattern;

use super::*;

impl<'a> Reader<'_, 'a> {
    fn patterns(&mut self, nodes: &'a [Node]) -> Result<Vec<Pattern>> {
        nodes.iter().map(|x| self.pattern(x)).collect()
    }

    pub(super) fn pattern(&mut self, node: &'a Node) -> Result<Pattern> {
        let found = self.p.elaboration.patterns.get(&self.key(node)).cloned();
        let ty = match &found {
            Some(x) => self.typed(x.ty),
            None => self.tables().ty(Type::Open),
        };
        let always = found.as_ref().is_some_and(|x| x.always);
        let pos = pos_of(node);
        let of = |kind| Pattern {
            pos,
            ty,
            always,
            kind,
        };
        let subtype = found.as_ref().and_then(|x| x.subtype);
        // A subtype's name around a pattern of its values adds nothing but
        // the rule.
        let inside = match (&node.kind, subtype) {
            (NodeKind::EnumPattern(x), Some(_)) => match self.enum_parts(node, x)? {
                Some(inner) => Pattern { ty, ..inner },
                None => of(PatternKind::Any),
            },
            _ => {
                let variant = found.and_then(|x| x.variant);
                let variant = variant.map(|x| self.decl_text(x).into());
                of(self.pattern_kind(node, ty, variant)?)
            }
        };
        Ok(match subtype {
            Some((subtype, true)) => of(PatternKind::Rule(self.typed(subtype), Box::new(inside))),
            _ => Pattern { always, ..inside },
        })
    }

    /// The pattern of a bare name written at `at`.
    fn name_pattern(&mut self, at: Pos, name: &str) -> Pattern {
        let pos = point(at).unwrap_or(Point::MADE);
        // A name a `derive` wrote starts with two.
        let local = match name.starts_with('_') && !name.starts_with("__") {
            true => None,
            false => Some(self.bind(at, name)),
        };
        Pattern {
            pos,
            ty: match local {
                Some(id) => self.locals[id.0 as usize].ty,
                None => self.tables().ty(Type::Open),
            },
            always: true,
            kind: match name {
                "_" => PatternKind::Any,
                _ => PatternKind::Name(local),
            },
        }
    }

    /// A pattern in brackets or braces. A name before them is of a type that
    /// wraps the collection, of a variant that holds it, or of a subtype.
    fn collection(&mut self, node: &'a Node, ty: Ty, variant: Option<Str>) -> Result<PatternKind> {
        let pos = pos_of(node);
        if let Type::Named(decl, _) = &*self.kind(ty) {
            let shape = self.tables().decl(*decl).shape.clone();
            let (name, own) = match &shape {
                Shape::Wrapper {
                    inner: Some(inner), ..
                } => (None, *inner),
                Shape::Enum(variants) => {
                    let found = variants.iter().find(|x| Some(&x.name) == variant.as_ref());
                    match found.map(|x| &x.payload) {
                        Some(&(Payload::Value { ty, .. } | Payload::Embedded(ty))) => (variant, ty),
                        _ => return gap("the parts of a variant that holds none"),
                    }
                }
                _ => return gap("a collection's pattern over no collection"),
            };
            let inner = self.held(ty, own);
            // A variant's value is what the type it embeds holds.
            let inner = match (&name, &*self.kind(inner)) {
                (Some(_), Type::Named(decl, _)) => match self.tables().decl(*decl).shape {
                    Shape::Wrapper {
                        inner: Some(part), ..
                    } => self.held(inner, part),
                    _ => inner,
                },
                _ => inner,
            };
            let inside = Box::new(Pattern {
                pos,
                ty: inner,
                always: false,
                kind: self.collection(node, inner, None)?,
            });
            return Ok(match name {
                None => PatternKind::Wrapper(inside),
                Some(variant) => PatternKind::Variant {
                    decl: *decl,
                    variant,
                    payload: Some(inside),
                    fields: None,
                    whole: None,
                },
            });
        }
        match &node.kind {
            NodeKind::MapPattern(x) => {
                let mut entries = Vec::new();
                for x in &x.entries {
                    let key = self.expr(&x.key)?;
                    entries.push((key, self.pattern(&x.pattern)?));
                }
                Ok(PatternKind::Map(self.lookup(ty)?, entries))
            }
            NodeKind::ListPattern(x) => self.list(x, ty, pos),
            _ => gap("a collection's pattern of another form"),
        }
    }

    fn list(&mut self, x: &'a ListPattern, ty: Ty, pos: Point) -> Result<PatternKind> {
        let set = matches!(&*self.kind(ty), Type::Set(_));
        let (heads, elements) = match set {
            true => (Vec::new(), self.exprs(&x.heads)?),
            false => (self.patterns(&x.heads)?, Vec::new()),
        };
        let rest = match x.tail_spread.as_deref() {
            None if x.bare_rest => Some(Box::new(Pattern {
                pos,
                ty,
                always: true,
                kind: PatternKind::Any,
            })),
            None => None,
            Some(rest) => Some(Box::new(self.pattern(rest)?)),
        };
        match &*self.kind(ty) {
            Type::Set(_) => Ok(PatternKind::Set(elements, rest)),
            Type::List(_) | Type::Vector(_) => Ok(PatternKind::List {
                heads,
                rest,
                tails: self.patterns(&x.tails)?,
            }),
            _ => gap("a collection's pattern over no collection"),
        }
    }

    fn pattern_kind(
        &mut self,
        node: &'a Node,
        ty: Ty,
        variant: Option<Str>,
    ) -> Result<PatternKind> {
        let of = place(&node.head);
        Ok(match &node.kind {
            NodeKind::WildcardPattern(_) => PatternKind::Any,
            NodeKind::IdentPattern(x) => self.name_pattern(node.head.pos, &x.name).kind,
            NodeKind::CodepointLit(x) => {
                let Type::Named(..) = &*self.kind(ty) else {
                    return gap("a codepoint pattern of another type");
                };
                let ty = self.tables().ty(Type::Int);
                let value = ExprKind::Int(i64::from(u32::from(x.value)));
                PatternKind::Wrapper(Box::new(Pattern {
                    pos: of.pos,
                    ty,
                    always: false,
                    kind: PatternKind::Literal(Expr {
                        span: of.span,
                        ..bare(of.pos, ty, value)
                    }),
                }))
            }
            NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_)
            | NodeKind::StringLit(_) => PatternKind::Literal(Expr {
                span: of.span,
                ..bare(of.pos, ty, self.literal_kind(node, ty)?)
            }),
            NodeKind::Binary(x) => {
                let NodeKind::StringLit(text) = &x.left.kind else {
                    return gap("a pattern of a prefix that is no text");
                };
                let left = place(&x.left.head);
                let text: Str = (&*text.value).into();
                let string = self.tables().ty(Type::String);
                let prefix = Expr {
                    span: left.span,
                    ..bare(left.pos, string, ExprKind::Text(text.clone()))
                };
                let rest = self.pattern(&x.right)?;
                PatternKind::Prefix(prefix, text, Box::new(rest))
            }
            NodeKind::TuplePattern(x) => PatternKind::Tuple(self.patterns(&x.patterns)?),
            NodeKind::OrPattern(x) => {
                // What one inside another names is the outer one's too.
                let within = self.shared.is_some();
                self.shared.get_or_insert_default();
                let choices = self.patterns(&x.alternatives);
                if !within {
                    self.shared = None;
                }
                PatternKind::Or(choices?)
            }
            NodeKind::AsPattern(x) => {
                let inner = self.pattern(&x.pattern)?;
                PatternKind::As(Box::new(inner), self.bind(x.name_pos, &x.name))
            }
            NodeKind::ListPattern(_) | NodeKind::MapPattern(_) => {
                return self.collection(node, ty, variant);
            }
            NodeKind::StructPattern(x) => {
                let fields = self.field_patterns(x, of.pos)?;
                match (&*self.kind(ty), variant) {
                    (Type::Record(_), _) => PatternKind::Record(fields),
                    (Type::Named(decl, _), Some(variant)) => PatternKind::Variant {
                        decl: *decl,
                        variant,
                        payload: None,
                        fields: Some(fields),
                        whole: None,
                    },
                    (Type::Named(decl, _), None) => PatternKind::Struct(*decl, fields),
                    _ => return gap("a struct pattern over no struct"),
                }
            }
            NodeKind::EnumPattern(x) => return self.enum_pattern(node, x, ty, variant),
            other => {
                let name = nomi_syntax::shape::Shape::name(other);
                return gap(format!("a pattern: {name}"));
            }
        })
    }

    fn field_patterns(
        &mut self,
        x: &'a ast::StructPattern,
        pos: Point,
    ) -> Result<Vec<(Str, Pattern)>> {
        let mut out = Vec::new();
        for x in &x.fields {
            let pattern = match x.pattern.as_deref() {
                None => Pattern {
                    pos,
                    ..self.name_pattern(x.binding_pos, &x.binding)
                },
                Some(pattern) => self.pattern(pattern)?,
            };
            out.push(((&*x.name).into(), pattern));
        }
        Ok(out)
    }

    /// What a pattern with a name before it has in its parentheses, or after
    /// it.
    fn enum_parts(&mut self, node: &'a Node, x: &'a ast::EnumPattern) -> Result<Option<Pattern>> {
        let named = match &*x.binding {
            "" => None,
            name => {
                let at = Pos::new(node.head.pos.line, x.binding_col);
                Some(Pattern {
                    pos: pos_of(node),
                    ..self.name_pattern(at, name)
                })
            }
        };
        let payload = match x.payload.as_deref() {
            None => None,
            Some(payload) => Some(self.pattern(payload)?),
        };
        Ok(named.or(payload))
    }

    fn enum_pattern(
        &mut self,
        node: &'a Node,
        x: &'a ast::EnumPattern,
        ty: Ty,
        variant: Option<Str>,
    ) -> Result<PatternKind> {
        let inside = self.enum_parts(node, x)?.map(Box::new);
        let wrapper = |x: Option<_>| x.map_or(PatternKind::Any, PatternKind::Wrapper);
        let decl = match &*self.kind(ty) {
            Type::Unit => return Ok(PatternKind::Any),
            // `self(n)`, in an interface whose types are all `type`s.
            Type::Param(_) => return Ok(wrapper(inside)),
            Type::Bool => TypeId(u32::MAX),
            Type::Named(decl, _) => match self.tables().decl(*decl).shape {
                Shape::Wrapper { .. } => return Ok(wrapper(inside)),
                _ => *decl,
            },
            _ => return gap("a variant pattern over no enum"),
        };
        let Some(variant) = variant else {
            return gap("a pattern's variant the checker did not record");
        };
        Ok(PatternKind::Variant {
            decl,
            variant,
            payload: inside,
            fields: None,
            whole: None,
        })
    }
}
