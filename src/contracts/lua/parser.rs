use super::lexer::{lex, Keyword, Operator, Token, TokenKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    Len,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Callee {
    Name(String),
    Host { table: String, method: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(u64),
    Str(Vec<u8>),
    Bool(bool),
    Nil,
    Var(String),
    Field {
        base: String,
        field: String,
    },
    Unary {
        op: UnOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Call {
        callee: Callee,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    LocalAssign {
        names: Vec<String>,
        exprs: Vec<Expr>,
    },
    Assign {
        name: String,
        value: Expr,
    },
    Expression(Expr),
    If {
        clauses: Vec<(Expr, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    Repeat {
        body: Vec<Stmt>,
        cond: Expr,
    },
    ForNum {
        var: String,
        from: Expr,
        to: Expr,
        step: Option<Expr>,
        body: Vec<Stmt>,
    },
    Return {
        values: Vec<Expr>,
    },
    Break,
    Function {
        name: String,
        params: Vec<String>,
        body: Vec<Stmt>,
    },
    LocalFunction {
        name: String,
        params: Vec<String>,
        body: Vec<Stmt>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub statements: Vec<Stmt>,
}

pub fn parse(source: &str) -> Result<Program, String> {
    let tokens = lex(source)?;
    let mut parser = Parser { tokens, pos: 0 };
    parser.parse_program()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_kind(&self, ahead: usize) -> &Token {
        let idx = (self.pos + ahead).min(self.tokens.len() - 1);
        &self.tokens[idx]
    }

    fn next(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn error(&self, msg: &str) -> String {
        let line = self.peek().line;
        format!("{} at line {}", msg, line)
    }

    fn is_kw(&self, kw: Keyword) -> bool {
        matches!(&self.peek().kind, TokenKind::Kw(k) if *k == kw)
    }

    fn is_op(&self, op: Operator) -> bool {
        matches!(&self.peek().kind, TokenKind::Op(o) if *o == op)
    }

    fn expect_kw(&mut self, kw: Keyword) -> Result<(), String> {
        if self.is_kw(kw) {
            self.next();
            Ok(())
        } else {
            Err(self.error("expected keyword"))
        }
    }

    fn expect_op(&mut self, op: Operator) -> Result<(), String> {
        if self.is_op(op) {
            self.next();
            Ok(())
        } else {
            Err(self.error("expected operator"))
        }
    }

    fn expect_ident(&mut self) -> Result<String, String> {
        match &self.peek().kind {
            TokenKind::Ident(name) => {
                let name = name.clone();
                self.next();
                Ok(name)
            }
            _ => Err(self.error("expected identifier")),
        }
    }

    fn parse_program(&mut self) -> Result<Program, String> {
        let mut statements = Vec::new();
        while !matches!(self.peek().kind, TokenKind::Eof) {
            let is_top_level_def = matches!(self.peek().kind, TokenKind::Kw(Keyword::Function))
                || matches!(self.peek().kind, TokenKind::Kw(Keyword::Local))
                    && matches!(self.peek_kind(1).kind, TokenKind::Kw(Keyword::Function));
            if is_top_level_def {
                statements.push(self.parse_statement()?);
            } else {
                return Err(self.error("only function definitions are allowed at the top level"));
            }
        }
        Ok(Program { statements })
    }

    fn parse_statement(&mut self) -> Result<Stmt, String> {
        match &self.peek().kind {
            TokenKind::Kw(Keyword::Local) => self.parse_local(),
            TokenKind::Kw(Keyword::If) => self.parse_if(),
            TokenKind::Kw(Keyword::While) => self.parse_while(),
            TokenKind::Kw(Keyword::Repeat) => self.parse_repeat(),
            TokenKind::Kw(Keyword::For) => self.parse_for(),
            TokenKind::Kw(Keyword::Return) => self.parse_return(),
            TokenKind::Kw(Keyword::Break) => {
                self.next();
                Ok(Stmt::Break)
            }
            TokenKind::Kw(Keyword::Function) => {
                self.next();
                let name = self.expect_ident()?;
                let (params, body) = self.parse_func_tail()?;
                Ok(Stmt::Function { name, params, body })
            }
            _ => self.parse_expr_statement(),
        }
    }

    fn parse_local(&mut self) -> Result<Stmt, String> {
        self.next();
        if self.is_kw(Keyword::Function) {
            self.next();
            let name = self.expect_ident()?;
            let (params, body) = self.parse_func_tail()?;
            return Ok(Stmt::LocalFunction { name, params, body });
        }
        let mut names = Vec::new();
        names.push(self.expect_ident()?);
        while self.is_op(Operator::Comma) {
            self.next();
            names.push(self.expect_ident()?);
        }
        let mut exprs = Vec::new();
        if self.is_op(Operator::Assign) {
            self.next();
            exprs.push(self.parse_expr()?);
            while self.is_op(Operator::Comma) {
                self.next();
                exprs.push(self.parse_expr()?);
            }
        }
        Ok(Stmt::LocalAssign { names, exprs })
    }

    fn parse_if(&mut self) -> Result<Stmt, String> {
        self.next();
        let mut clauses = Vec::new();
        let cond = self.parse_expr()?;
        self.expect_kw(Keyword::Then)?;
        let body = self.parse_if_clause_body()?;
        clauses.push((cond, body));
        let mut else_body = None;
        while self.is_kw(Keyword::Elseif) {
            self.next();
            let cond = self.parse_expr()?;
            self.expect_kw(Keyword::Then)?;
            let body = self.parse_if_clause_body()?;
            clauses.push((cond, body));
        }
        if self.is_kw(Keyword::Else) {
            self.next();
            else_body = Some(self.parse_if_clause_body()?);
        }
        self.expect_kw(Keyword::End)?;
        Ok(Stmt::If { clauses, else_body })
    }

    fn parse_if_clause_body(&mut self) -> Result<Vec<Stmt>, String> {
        let mut statements = Vec::new();
        while !self.is_kw(Keyword::End)
            && !self.is_kw(Keyword::Elseif)
            && !self.is_kw(Keyword::Else)
            && !matches!(self.peek().kind, TokenKind::Eof)
        {
            statements.push(self.parse_statement()?);
        }
        if matches!(self.peek().kind, TokenKind::Eof) {
            return Err(self.error("unexpected end of file in block"));
        }
        Ok(statements)
    }

    fn parse_while(&mut self) -> Result<Stmt, String> {
        self.next();
        let cond = self.parse_expr()?;
        self.expect_kw(Keyword::Do)?;
        let body = self.parse_block(Keyword::End)?;
        self.expect_kw(Keyword::End)?;
        Ok(Stmt::While { cond, body })
    }

    fn parse_repeat(&mut self) -> Result<Stmt, String> {
        self.next();
        let body = self.parse_block(Keyword::Until)?;
        self.expect_kw(Keyword::Until)?;
        let cond = self.parse_expr()?;
        Ok(Stmt::Repeat { body, cond })
    }

    fn parse_for(&mut self) -> Result<Stmt, String> {
        self.next();
        let var = self.expect_ident()?;
        if self.is_kw(Keyword::In) {
            return Err(self.error("generic for is not supported (numeric for only)"));
        }
        self.expect_op(Operator::Assign)?;
        let from = self.parse_expr()?;
        self.expect_op(Operator::Comma)?;
        let to = self.parse_expr()?;
        let step = if self.is_op(Operator::Comma) {
            self.next();
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect_kw(Keyword::Do)?;
        let body = self.parse_block(Keyword::End)?;
        self.expect_kw(Keyword::End)?;
        Ok(Stmt::ForNum {
            var,
            from,
            to,
            step,
            body,
        })
    }

    fn parse_return(&mut self) -> Result<Stmt, String> {
        self.next();
        let mut values = Vec::new();
        if !matches!(
            self.peek().kind,
            TokenKind::Eof
                | TokenKind::Kw(Keyword::End)
                | TokenKind::Kw(Keyword::Elseif)
                | TokenKind::Kw(Keyword::Else)
                | TokenKind::Kw(Keyword::Until)
        ) {
            values.push(self.parse_expr()?);
            while self.is_op(Operator::Comma) {
                self.next();
                values.push(self.parse_expr()?);
            }
        }
        Ok(Stmt::Return { values })
    }

    fn parse_expr_statement(&mut self) -> Result<Stmt, String> {
        let expr = self.parse_expr()?;
        if self.is_op(Operator::Assign) {
            let name = match expr {
                Expr::Var(name) => name,
                _ => return Err(self.error("assignment target must be a simple local variable")),
            };
            self.next();
            let value = self.parse_expr()?;
            if self.is_op(Operator::Comma) {
                return Err(self.error("multiple assignment is not supported"));
            }
            return Ok(Stmt::Assign { name, value });
        }
        Ok(Stmt::Expression(expr))
    }

    fn parse_func_tail(&mut self) -> Result<(Vec<String>, Vec<Stmt>), String> {
        self.expect_op(Operator::LParen)?;
        let mut params = Vec::new();
        if !self.is_op(Operator::RParen) {
            params.push(self.expect_ident()?);
            while self.is_op(Operator::Comma) {
                self.next();
                params.push(self.expect_ident()?);
            }
        }
        self.expect_op(Operator::RParen)?;
        let body = self.parse_block(Keyword::End)?;
        self.expect_kw(Keyword::End)?;
        Ok((params, body))
    }

    fn parse_block(&mut self, terminator: Keyword) -> Result<Vec<Stmt>, String> {
        let mut statements = Vec::new();
        while !self.is_kw(terminator) && !matches!(self.peek().kind, TokenKind::Eof) {
            statements.push(self.parse_statement()?);
        }
        if matches!(self.peek().kind, TokenKind::Eof) {
            return Err(self.error("unexpected end of file in block"));
        }
        Ok(statements)
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_binary(1)
    }

    fn parse_binary(&mut self, min_prec: u8) -> Result<Expr, String> {
        let mut lhs = if self.is_op(Operator::Minus)
            || self.is_op(Operator::Hash)
            || self.is_kw(Keyword::Not)
        {
            let (op, expr) = self.parse_unary()?;
            Expr::Unary { op, expr }
        } else {
            self.parse_primary()?
        };

        loop {
            let op = match &self.peek().kind {
                TokenKind::Kw(Keyword::Or) => Some((BinOp::Or, 1)),
                TokenKind::Kw(Keyword::And) => Some((BinOp::And, 2)),
                TokenKind::Op(Operator::Lt) => Some((BinOp::Lt, 3)),
                TokenKind::Op(Operator::Gt) => Some((BinOp::Gt, 3)),
                TokenKind::Op(Operator::Le) => Some((BinOp::Le, 3)),
                TokenKind::Op(Operator::Ge) => Some((BinOp::Ge, 3)),
                TokenKind::Op(Operator::Ne) => Some((BinOp::Ne, 3)),
                TokenKind::Op(Operator::Eq) => Some((BinOp::Eq, 3)),
                TokenKind::Op(Operator::BitOr) => Some((BinOp::BitOr, 4)),
                TokenKind::Op(Operator::BitXor) => Some((BinOp::BitXor, 5)),
                TokenKind::Op(Operator::BitAnd) => Some((BinOp::BitAnd, 6)),
                TokenKind::Op(Operator::Shl) => Some((BinOp::Shl, 7)),
                TokenKind::Op(Operator::Shr) => Some((BinOp::Shr, 7)),
                TokenKind::Op(Operator::Concat) => Some((BinOp::Concat, 8)),
                TokenKind::Op(Operator::Plus) => Some((BinOp::Add, 9)),
                TokenKind::Op(Operator::Minus) => Some((BinOp::Sub, 9)),
                TokenKind::Op(Operator::Star) => Some((BinOp::Mul, 10)),
                TokenKind::Op(Operator::Slash) => Some((BinOp::Div, 10)),
                TokenKind::Op(Operator::Percent) => Some((BinOp::Mod, 10)),
                _ => None,
            };

            let Some((op, prec)) = op else { break };
            if prec < min_prec {
                break;
            }
            self.next();
            let next_min = if op == BinOp::Concat { prec } else { prec + 1 };
            let rhs = self.parse_binary(next_min)?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }

        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<(UnOp, Box<Expr>), String> {
        let (op, _line) = if self.is_op(Operator::Minus) {
            (UnOp::Neg, self.peek().line)
        } else if self.is_op(Operator::Hash) {
            (UnOp::Len, self.peek().line)
        } else {
            (UnOp::Not, self.peek().line)
        };
        self.next();
        let expr = self.parse_unary_inner()?;
        let _ = _line;
        Ok((op, expr))
    }

    fn parse_unary_inner(&mut self) -> Result<Box<Expr>, String> {
        if self.is_op(Operator::Minus) || self.is_op(Operator::Hash) || self.is_kw(Keyword::Not) {
            let (op, expr) = self.parse_unary()?;
            Ok(Box::new(Expr::Unary { op, expr }))
        } else {
            Ok(Box::new(self.parse_primary()?))
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match &self.peek().kind {
            TokenKind::Number(n) => {
                let n = *n;
                self.next();
                Ok(Expr::Number(n))
            }
            TokenKind::Str(_) => {
                if let TokenKind::Str(s) = &self.next().kind {
                    Ok(Expr::Str(s.clone()))
                } else {
                    unreachable!()
                }
            }
            TokenKind::Kw(Keyword::True) => {
                self.next();
                Ok(Expr::Bool(true))
            }
            TokenKind::Kw(Keyword::False) => {
                self.next();
                Ok(Expr::Bool(false))
            }
            TokenKind::Kw(Keyword::Nil) => {
                self.next();
                Ok(Expr::Nil)
            }
            TokenKind::Op(Operator::LParen) => {
                self.next();
                let expr = self.parse_expr()?;
                self.expect_op(Operator::RParen)?;
                Ok(expr)
            }
            TokenKind::Ident(_) => self.parse_prefix(),
            _ => Err(self.error("unexpected token in expression")),
        }
    }

    fn parse_prefix(&mut self) -> Result<Expr, String> {
        let base = self.expect_ident()?;
        if self.is_op(Operator::Dot) {
            self.next();
            let field = self.expect_ident()?;
            if self.is_op(Operator::Dot) {
                return Err(self.error("nested field access is not supported"));
            }
            if self.is_op(Operator::LParen) {
                self.next();
                let args = self.parse_call_args()?;
                return Ok(Expr::Call {
                    callee: Callee::Host {
                        table: base,
                        method: field,
                    },
                    args,
                });
            }
            return Ok(Expr::Field { base, field });
        }
        if self.is_op(Operator::Colon) {
            return Err(self.error("method call syntax (:) is not supported"));
        }
        if self.is_op(Operator::LParen) {
            self.next();
            let args = self.parse_call_args()?;
            return Ok(Expr::Call {
                callee: Callee::Name(base),
                args,
            });
        }
        Ok(Expr::Var(base))
    }

    fn parse_call_args(&mut self) -> Result<Vec<Expr>, String> {
        let mut args = Vec::new();
        if !self.is_op(Operator::RParen) {
            args.push(self.parse_expr()?);
            while self.is_op(Operator::Comma) {
                self.next();
                args.push(self.parse_expr()?);
            }
        }
        self.expect_op(Operator::RParen)?;
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_method() {
        let src = "function ping() return 42 end";
        let program = parse(src).unwrap();
        assert_eq!(program.statements.len(), 1);
    }

    #[test]
    fn test_parse_if_while() {
        let src = r#"
function run(n)
    local x = 0
    if n > 0 then
        x = n
    else
        x = 0 - n
    end
    while x > 0 do
        x = x - 1
    end
    return x
end
"#;
        let program = parse(src).unwrap();
        assert_eq!(program.statements.len(), 1);
    }

    #[test]
    fn test_parse_host_call() {
        let src = "function s() storage.set(\"k\", 1) end";
        let program = parse(src).unwrap();
        assert_eq!(program.statements.len(), 1);
    }

    #[test]
    fn test_parse_precedence() {
        let src = "function f() return 1 + 2 * 3 end";
        let program = parse(src).unwrap();
        assert_eq!(program.statements.len(), 1);
    }

    #[test]
    fn test_parse_error_on_top_level_expr() {
        assert!(parse("local x = 1").is_err());
    }

    #[test]
    fn test_parse_repeat_for() {
        let src = r#"
function f()
    local i = 0
    for j = 1, 10, 2 do
        i = i + j
    end
    repeat
        i = i - 1
    until i == 0
    return i
end
"#;
        assert!(parse(src).is_ok());
    }
}
