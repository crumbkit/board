//! The depth of a parsed syntax tree, found with an explicit stack so that
//! walking a tree of any depth takes no more stack than a shallow one.

use starlark::codemap::Span;
use starlark::syntax::AstModule;
use starlark::syntax::ast::{
    ArgumentP, AssignTargetP, AstAssignTarget, AstExpr, AstParameter, AstStmt, AstTypeExpr,
    ClauseP, ExprP, ForClause, ParameterP, StmtP,
};

/// The levels a `lambda` or a `def` counts. Compiling one nests a whole
/// function scope, which takes several times the stack of an expression.
const FUNCTION_LEVELS: usize = 4;

/// The first line, 1-based, of a node of `ast` that nests more than
/// `limit` levels deep. Each statement, expression and assignment target
/// counts one level, and each `lambda` and `def` [`FUNCTION_LEVELS`]; a
/// parameter's default value and a type sit one level inside their
/// function.
pub(crate) fn deepest(ast: &AstModule, limit: usize) -> Option<usize> {
    let mut stack = vec![(Node::Stmt(ast.statement()), 0)];
    let mut children = Vec::new();
    while let Some((node, above)) = stack.pop() {
        let depth = above + node.levels();
        if depth > limit {
            return Some(ast.file_span(node.span()).resolve_span().begin.line + 1);
        }
        node.children(&mut children);
        // Reversed, so the walk meets the nodes in source order.
        stack.extend(children.drain(..).rev().map(|child| (child, depth)));
    }
    None
}

/// A node of the tree that can hold others.
#[derive(Clone, Copy)]
enum Node<'a> {
    Stmt(&'a AstStmt),
    Expr(&'a AstExpr),
    Target(&'a AstAssignTarget),
}

impl<'a> Node<'a> {
    fn span(self) -> Span {
        match self {
            Self::Stmt(stmt) => stmt.span,
            Self::Expr(expr) => expr.span,
            Self::Target(target) => target.span,
        }
    }

    fn levels(self) -> usize {
        match self {
            Self::Stmt(stmt) if matches!(stmt.node, StmtP::Def(_)) => FUNCTION_LEVELS,
            Self::Expr(expr) if matches!(expr.node, ExprP::Lambda(_)) => FUNCTION_LEVELS,
            Self::Stmt(_) | Self::Expr(_) | Self::Target(_) => 1,
        }
    }

    /// Pushes each node this one holds onto `out`, in source order. The
    /// matches name every variant, so a variant a later starlark adds fails
    /// to compile here until it is walked.
    fn children(self, out: &mut Vec<Node<'a>>) {
        match self {
            Self::Stmt(stmt) => stmt_children(stmt, out),
            Self::Expr(expr) => expr_children(expr, out),
            Self::Target(target) => match &target.node {
                AssignTargetP::Tuple(targets) => out.extend(targets.iter().map(Node::Target)),
                AssignTargetP::Index(pair) => {
                    out.extend([Node::Expr(&pair.0), Node::Expr(&pair.1)]);
                }
                AssignTargetP::Dot(object, _) => out.push(Node::Expr(object)),
                AssignTargetP::Identifier(_) => {}
            },
        }
    }
}

fn stmt_children<'a>(stmt: &'a AstStmt, out: &mut Vec<Node<'a>>) {
    match &stmt.node {
        StmtP::Break | StmtP::Continue | StmtP::Pass | StmtP::Load(_) => {}
        StmtP::Return(value) => out.extend(value.iter().map(Node::Expr)),
        StmtP::Expression(expr) => out.push(Node::Expr(expr)),
        StmtP::Assign(assign) => {
            out.push(Node::Target(&assign.lhs));
            typed(assign.ty.as_ref(), out);
            out.push(Node::Expr(&assign.rhs));
        }
        StmtP::AssignModify(target, _, value) => {
            out.extend([Node::Target(target), Node::Expr(value)]);
        }
        StmtP::Statements(stmts) => out.extend(stmts.iter().map(Node::Stmt)),
        StmtP::If(condition, then) => out.extend([Node::Expr(condition), Node::Stmt(then)]),
        StmtP::IfElse(condition, branches) => out.extend([
            Node::Expr(condition),
            Node::Stmt(&branches.0),
            Node::Stmt(&branches.1),
        ]),
        StmtP::For(each) => out.extend([
            Node::Target(&each.var),
            Node::Expr(&each.over),
            Node::Stmt(&each.body),
        ]),
        StmtP::Def(def) => {
            parameters(&def.params, out);
            typed(def.return_type.as_deref(), out);
            out.push(Node::Stmt(&def.body));
        }
    }
}

fn expr_children<'a>(expr: &'a AstExpr, out: &mut Vec<Node<'a>>) {
    match &expr.node {
        ExprP::Identifier(_) | ExprP::Literal(_) => {}
        ExprP::Tuple(items) | ExprP::List(items) => out.extend(items.iter().map(Node::Expr)),
        ExprP::Dot(object, _) => out.push(Node::Expr(object)),
        ExprP::Call(function, args) => {
            out.push(Node::Expr(function));
            out.extend(args.args.iter().map(|arg| match &arg.node {
                ArgumentP::Positional(value)
                | ArgumentP::Named(_, value)
                | ArgumentP::Args(value)
                | ArgumentP::KwArgs(value) => Node::Expr(value),
            }));
        }
        ExprP::Index(pair) => out.extend([Node::Expr(&pair.0), Node::Expr(&pair.1)]),
        ExprP::Index2(triple) | ExprP::If(triple) => out.extend([
            Node::Expr(&triple.0),
            Node::Expr(&triple.1),
            Node::Expr(&triple.2),
        ]),
        ExprP::Slice(object, low, high, stride) => {
            out.push(Node::Expr(object));
            out.extend(
                [low, high, stride]
                    .into_iter()
                    .flatten()
                    .map(|x| Node::Expr(x)),
            );
        }
        ExprP::Lambda(lambda) => {
            parameters(&lambda.params, out);
            out.push(Node::Expr(&lambda.body));
        }
        ExprP::Not(operand)
        | ExprP::Minus(operand)
        | ExprP::Plus(operand)
        | ExprP::BitNot(operand) => out.push(Node::Expr(operand)),
        ExprP::Op(left, _, right) => out.extend([Node::Expr(left), Node::Expr(right)]),
        ExprP::Dict(pairs) => {
            out.extend(
                pairs
                    .iter()
                    .flat_map(|(key, value)| [Node::Expr(key), Node::Expr(value)]),
            );
        }
        ExprP::ListComprehension(item, first, clauses) => {
            out.push(Node::Expr(item));
            comprehension(first, clauses, out);
        }
        ExprP::DictComprehension(pair, first, clauses) => {
            out.extend([Node::Expr(&pair.0), Node::Expr(&pair.1)]);
            comprehension(first, clauses, out);
        }
        ExprP::FString(fstring) => out.extend(fstring.expressions.iter().map(Node::Expr)),
    }
}

/// The default values and types of a function's parameters.
fn parameters<'a>(params: &'a [AstParameter], out: &mut Vec<Node<'a>>) {
    for param in params {
        match &param.node {
            ParameterP::Slash | ParameterP::NoArgs => {}
            ParameterP::Normal(_, ty, default) => {
                typed(ty.as_deref(), out);
                out.extend(default.as_deref().map(Node::Expr));
            }
            ParameterP::Args(_, ty) | ParameterP::KwArgs(_, ty) => typed(ty.as_deref(), out),
        }
    }
}

fn typed<'a>(ty: Option<&'a AstTypeExpr>, out: &mut Vec<Node<'a>>) {
    out.extend(ty.map(|ty| Node::Expr(&ty.node.expr)));
}

fn comprehension<'a>(
    first: &'a ForClause,
    clauses: &'a [starlark::syntax::ast::Clause],
    out: &mut Vec<Node<'a>>,
) {
    out.extend([Node::Target(&first.var), Node::Expr(&first.over)]);
    for clause in clauses {
        match clause {
            ClauseP::For(each) => out.extend([Node::Target(&each.var), Node::Expr(&each.over)]),
            ClauseP::If(condition) => out.push(Node::Expr(condition)),
        }
    }
}
