//! Operators and pipes.

use nomi_check::elaborate::{self as recorded, Reach};

use super::calls::{value, Written};
use super::stmts::text;
use super::*;

/// The function of its interface that an operator calls.
fn function(op: &str) -> Option<&'static str> {
    Some(match op {
        "==" | "!=" => "equal?",
        "<" | "<=" | ">" | ">=" => "compare",
        "+" => "add",
        "-" => "subtract",
        "*" => "multiply",
        "/" => "divide",
        "&&&" => "bitwise_and",
        "|||" => "bitwise_or",
        "^^^" => "bitwise_xor",
        "<<<" => "shift_left",
        ">>>" => "shift_right",
        "~~~" => "bitwise_not",
        _ => return None,
    })
}

impl<'a> Reader<'_, 'a> {
    fn operator(&self, through: &recorded::Through, op: &str) -> Result<Callee> {
        match function(op) {
            Some(name) => self.answer(through, name),
            None => gap(format!("the operator {op} of a type parameter")),
        }
    }

    fn through(&self, node: &Node) -> Result<recorded::Through> {
        match self.p.elaboration.operators.get(&self.key(node)) {
            Some(through) => Ok(through.clone()),
            None => gap("an operator the checker did not record"),
        }
    }

    pub(super) fn unary(&mut self, node: &'a Node, x: &'a ast::Unary, ty: Ty) -> Result<ExprKind> {
        let operand = self.boxed(&x.right)?;
        match x.op.0 {
            "not" => Ok(ExprKind::Not(operand)),
            "-" => Ok(ExprKind::Negate(operand)),
            "~~~" if matches!(&*self.kind(operand.ty), Type::Int) => Ok(ExprKind::BitNot(operand)),
            "~~~" => {
                let _ = ty;
                let callee = self.operator(&self.through(node)?, "~~~")?;
                // A report shows an operator's value alone.
                let operand = Expr {
                    shown: None,
                    ..*operand
                };
                Ok(call_of(callee, operand, false))
            }
            other => gap(format!("the operator {other}")),
        }
    }

    /// Whether the operators of `ty` are the machine's own.
    fn machine(&self, ty: Ty) -> bool {
        match &*self.kind(ty) {
            Type::Named(decl, _) => &*self.tables().decl(*decl).module == "std/dynamic",
            Type::Dyn(..) | Type::Both(_) | Type::Param(_) => false,
            _ => true,
        }
    }

    pub(super) fn binary(
        &mut self,
        node: &'a Node,
        x: &'a ast::Binary,
        ty: Ty,
    ) -> Result<ExprKind> {
        let op = x.op.0;
        match op {
            "|>" => return self.pipe(node, x, ty),
            "in" => return self.contains(node, x, ty),
            _ => {}
        }
        let left = self.boxed(&x.left)?;
        let right = self.boxed(&x.right)?;
        match op {
            "and" => return Ok(ExprKind::And(left, right)),
            "or" => return Ok(ExprKind::Or(left, right)),
            _ => {}
        }
        let through = self.through(node)?;
        let by = match through.reach {
            Some(Reach::Impl(by)) => Some(by),
            Some(_) => None,
            None => return gap("an operator the checker did not settle"),
        };
        let compare = match op {
            "==" => Some(CompareOp::Eq),
            "!=" => Some(CompareOp::Ne),
            "<" => Some(CompareOp::Lt),
            "<=" => Some(CompareOp::Le),
            ">" => Some(CompareOp::Gt),
            ">=" => Some(CompareOp::Ge),
            _ => None,
        };
        if let Some(compare) = compare {
            let shape = matches!(through.reach, Some(Reach::Structure));
            if shape || (by.is_some() && self.machine(left.ty)) {
                return Ok(ExprKind::Compare(
                    compare,
                    self.typed(through.receiver),
                    left,
                    right,
                ));
            }
            let using = match compare {
                CompareOp::Eq | CompareOp::Ne => OperatorUse::Equal(compare),
                _ => OperatorUse::Rank(compare),
            };
            let callee = self.operator(&through, op)?;
            return Ok(ExprKind::Operator(using, callee, left, right));
        }
        let arith = match op {
            "+" => ArithOp::Add,
            "-" => ArithOp::Sub,
            "*" => ArithOp::Mul,
            "/" => ArithOp::Div,
            "&&&" => ArithOp::And,
            "|||" => ArithOp::Or,
            "^^^" => ArithOp::Xor,
            "<<<" => ArithOp::Shl,
            ">>>" => ArithOp::Shr,
            other => return gap(format!("the operator {other}")),
        };
        let std = |x| &*self.world.sources[self.p.impls[x].file].package == "std";
        if by.is_some_and(std) {
            match (&*self.kind(left.ty), arith) {
                (Type::String | Type::List(_), ArithOp::Add) => {
                    return Ok(ExprKind::Join(left, right));
                }
                (Type::Int | Type::Float | Type::Decimal, _) => {
                    return Ok(ExprKind::Arith(arith, left, right));
                }
                _ => {}
            }
        }
        let callee = self.operator(&through, op)?;
        Ok(ExprKind::Operator(OperatorUse::Value, callee, left, right))
    }

    /// `x in xs`, a call that is given what the text writes last first.
    fn contains(&mut self, node: &'a Node, x: &'a ast::Binary, ty: Ty) -> Result<ExprKind> {
        let at = place(&node.head).pos;
        let written = Written {
            func: None,
            args: vec![&x.right, &x.left],
            pos: at,
        };
        let mut kind = self.call(node, written, ty, None)?;
        let ExprKind::Call(made) = &mut kind else {
            return gap("an `in` that is no call");
        };
        made.member = true;
        made.through = Through::Interface;
        let Some(Arg::Value(value)) = made.args.get_mut(1) else {
            return gap("an `in` of no value");
        };
        let looked = Expr {
            steps: std::mem::take(&mut value.steps),
            kind: ExprKind::Looked,
            ..value.clone()
        };
        let value = std::mem::replace(value, looked);
        let call = bare(at, ty, kind);
        Ok(ExprKind::In(Box::new(value), Box::new(call)))
    }

    // --- pipes --------------------------------------------------------------

    fn pipe(&mut self, node: &'a Node, x: &'a ast::Binary, ty: Ty) -> Result<ExprKind> {
        let of = match &x.right.kind {
            NodeKind::Unwrap(x) => place(&x.expr.head),
            _ => place(&x.right.head),
        };
        let start = of.start.unwrap_or(of.pos);
        let head = self.expr(&x.left)?;
        let piped = Expr {
            span: head.span,
            ..bare(head.pos, head.ty, ExprKind::Unit)
        };
        let piped = Expr {
            kind: ExprKind::Piped(Box::new(head), texts::stage(&x.left), start),
            ..piped
        };
        let stage = self.pipe_stage((node, x), &x.right, piped, ty)?;
        let text = format!("|> {}", texts::stage(&x.right)).into();
        let of = place(&x.right.head);
        let start = of.start.unwrap_or(of.pos);
        Ok(ExprKind::Pipe(Box::new(stage), text, start))
    }

    /// The stage `right` of the pipe `node`, which `piped` goes into.
    fn pipe_stage(
        &mut self,
        (node, whole): (&'a Node, &'a ast::Binary),
        right: &'a Node,
        piped: Expr,
        mut ty: Ty,
    ) -> Result<Expr> {
        let of = place(&right.head);
        let kind = match &right.kind {
            NodeKind::Call(x) => {
                let written = Written {
                    func: Some(&x.func),
                    args: x.args.iter().collect(),
                    pos: of.pos,
                };
                let kind = self.call(right, written, ty, Some(piped))?;
                if let ExprKind::Call(call) = &kind {
                    // Under a `must` or a `not`, the pipe's type is not the
                    // call's.
                    ty = self.answers(&call.callee).unwrap_or(ty);
                }
                kind
            }
            NodeKind::Then(x) => {
                let func = self.lambda(&x.lambda)?;
                let at = place(&x.lambda.head);
                let kind = call_of(value(func), piped, self.never(right));
                return Ok(Expr {
                    span: at.span,
                    ..bare(at.pos, ty, kind)
                });
            }
            NodeKind::Tap(x) => {
                let id = self.local("tapped", piped.ty, Point::MADE);
                let held = Expr {
                    kind: ExprKind::Local(id),
                    ..piped.clone()
                };
                let (func, at) = match (x.lambda.as_deref(), x.name.as_deref()) {
                    (Some(x), _) => (self.lambda(x)?, place(&x.head)),
                    (None, Some(x)) => (self.expr(x)?, place(&x.head)),
                    _ => return gap("a `tap` of nothing"),
                };
                let call = Expr {
                    span: at.span,
                    ..bare(
                        at.pos,
                        self.tables().ty(Type::Unit),
                        call_of(value(func), held, self.never(right)),
                    )
                };
                ExprKind::Tap(Box::new(piped), id, Box::new(call))
            }
            NodeKind::TryOp(ast::TryOp { expr: None }) => {
                let at = place(&node.head).pos;
                self.attempt(right, Box::new(piped), text(node), at)?
            }
            NodeKind::Dbg(ast::Dbg { expr: None }) => {
                ExprKind::Dbg(Box::new(piped), text(&whole.left))
            }
            NodeKind::Unwrap(x) => {
                let inner = self.pipe_stage((node, whole), &x.expr, piped, ty)?;
                let mut shown = node.clone();
                if let NodeKind::Binary(pipe) = &mut shown.kind {
                    pipe.right = x.expr.clone();
                }
                ExprKind::Must(Box::new(inner), texts::must(&shown))
            }
            NodeKind::Unary(x) if x.op.0 == "not" => {
                let inner = self.pipe_stage((node, whole), &x.right, piped, ty)?;
                ExprKind::Not(Box::new(inner))
            }
            NodeKind::Case(x) => {
                let arms = self.arms(&x.branches, true)?;
                ExprKind::Case(Box::new(Case {
                    subject: Some(piped),
                    arms,
                }))
            }
            NodeKind::If(x) => self.condition(x, Some(piped))?,
            NodeKind::Ident(_) | NodeKind::Todo(_) | NodeKind::Unreachable(_) => {
                let next = self.expr(right)?;
                ExprKind::After(Box::new(piped), Box::new(Expr { ty, ..next }))
            }
            other => {
                let name = nomi_syntax::shape::Shape::name(other);
                return gap(format!("a pipe stage: {name}"));
            }
        };
        Ok(Expr {
            span: of.span,
            ..bare(of.pos, ty, kind)
        })
    }

    /// Whether what the stage `at` calls does not end.
    fn never(&self, at: &Node) -> bool {
        let call = self.p.elaboration.calls.get(&self.key(at));
        call.is_some_and(|x| x.never_returns)
    }

    /// The lambda of a stage.
    fn lambda(&mut self, node: &'a Syntax<ast::Lambda>) -> Result<Expr> {
        let of = place(&node.head);
        let ty = self.ty(node.head.id);
        let Type::Func(types, result) = &*self.tables().kind(ty) else {
            return gap("a lambda with no type");
        };
        let (head, x) = ((&node.head, true), &node.kind);
        let made = self.closure(head, &x.params, &x.body, types, *result)?;
        Ok(Expr {
            span: of.span,
            ..bare(of.pos, ty, ExprKind::Lambda(Rc::new(made)))
        })
    }
}

/// A call of `callee`, which nothing names, with `value`.
fn call_of(callee: Callee, value: Expr, never: bool) -> ExprKind {
    ExprKind::Call(Box::new(Call {
        callee,
        args: vec![Arg::Value(value)],
        order: vec![0],
        never,
        by_name: false,
        of_module: false,
        member: false,
        through: Through::Unnamed,
    }))
}
