use super::analyze::{FunctionTable, Kind};
use super::parser::{BinOp, Callee, Expr, Program, Stmt, UnOp};
use crate::vm::bytecode::{Instruction, Opcode, Operand};
use std::collections::HashMap;

const REG_SP: u8 = 12;
const REG_SELECTOR: u8 = 13;
const REG_ARG_COUNT: u8 = 14;
const REG_RETURN: u8 = 15;
const SCRATCH_BASE: i64 = 8192;
const MAX_GENERAL_REGS: usize = 28;
const MAX_PARAMS: usize = 6;
const RESERVED_REGS: u32 = 0xF000;

#[derive(Debug, Clone, Copy)]
struct Value {
    reg: u8,
    kind: Kind,
}

#[derive(Debug, Clone, Copy)]
struct Local {
    reg: u8,
    kind: Kind,
}

struct Scope {
    locals: Vec<(String, Local)>,
}

pub fn generate(program: &Program, funcs: &FunctionTable) -> Result<Vec<Instruction>, String> {
    let mut c = Compiler {
        instrs: Vec::new(),
        reg_used: RESERVED_REGS,
        scopes: Vec::new(),
        label_counter: 0,
        label_pos: HashMap::new(),
        loop_ends: Vec::new(),
        funcs,
        method_labels: HashMap::new(),
        func_labels: HashMap::new(),
        in_method: false,
    };
    c.generate_program(program)?;
    c.resolve_labels()?;
    Ok(c.instrs)
}

pub fn method_selector(name: &str) -> u64 {
    let digest = blake3::hash(name.as_bytes());
    u64::from_le_bytes(digest.as_bytes()[..8].try_into().unwrap())
}

struct Compiler<'a> {
    instrs: Vec<Instruction>,
    reg_used: u32,
    scopes: Vec<Scope>,
    label_counter: usize,
    label_pos: HashMap<usize, usize>,
    loop_ends: Vec<usize>,
    funcs: &'a FunctionTable,
    method_labels: HashMap<String, usize>,
    func_labels: HashMap<String, usize>,
    in_method: bool,
}

impl<'a> Compiler<'a> {
    fn generate_program(&mut self, program: &Program) -> Result<(), String> {
        for stmt in &program.statements {
            if let Stmt::Function { name, .. } = stmt {
                if !self.funcs.get(name).is_some_and(|f| f.is_method) {
                    return Err(format!("internal error: '{}' is not a method", name));
                }
                let label = self.new_label();
                self.method_labels.insert(name.clone(), label);
            }
        }

        self.emit(Opcode::MOV, vec![reg(REG_SP), imm(SCRATCH_BASE)]);

        let method_names: Vec<String> = self.method_labels.keys().cloned().collect();
        for name in &method_names {
            let selector = method_selector(name);
            let c = self.alloc()?;
            self.emit(
                Opcode::EQ,
                vec![reg(c), reg(REG_SELECTOR), imm(selector as i64)],
            );
            self.emit(
                Opcode::JNZ,
                vec![reg(c), self.lbl(self.method_labels[name])],
            );
            self.free(c);
        }
        self.emit(Opcode::REVERT, vec![]);

        for stmt in &program.statements {
            self.compile_stmt(stmt)?;
        }
        Ok(())
    }

    fn compile_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::Function { name, params, body } => {
                let label = self.method_labels[name];
                self.place_label(label);
                self.compile_method(name, params, body)
            }
            Stmt::LocalFunction { name, params, body } => {
                let label = self.func_label_id(name);
                self.place_label(label);
                self.compile_function(name, params, body)
            }
            Stmt::LocalAssign { names, exprs } => {
                let mut values = Vec::new();
                for e in exprs {
                    values.push(self.compile_expr(e)?);
                }
                for (i, name) in names.iter().enumerate() {
                    let value = match values.get(i) {
                        Some(v) => *v,
                        None => {
                            let r = self.alloc()?;
                            self.emit(Opcode::MOV, vec![reg(r), imm(0)]);
                            Value {
                                reg: r,
                                kind: Kind::Num,
                            }
                        }
                    };
                    self.declare_local(name, value);
                }
                Ok(())
            }
            Stmt::Assign { name, value } => {
                let local = self
                    .lookup_local(name)
                    .ok_or_else(|| format!("assignment to undefined variable '{}'", name))?;
                let v = self.compile_expr(value)?;
                if v.kind != local.kind {
                    self.free(v.reg);
                    return Err(format!(
                        "type mismatch assigning to '{}' (expected {})",
                        name,
                        kind_str(local.kind)
                    ));
                }
                self.emit(Opcode::MOV, vec![reg(local.reg), reg(v.reg)]);
                self.free(v.reg);
                Ok(())
            }
            Stmt::Expression(expr) => {
                let v = self.compile_expr(expr)?;
                self.free(v.reg);
                Ok(())
            }
            Stmt::If { clauses, else_body } => {
                let end = self.new_label();
                for (cond, body) in clauses {
                    let next = self.new_label();
                    let c = self.compile_expr(cond)?;
                    self.emit(Opcode::JZ, vec![reg(c.reg), self.lbl(next)]);
                    self.free(c.reg);
                    self.push_scope();
                    self.compile_block(body)?;
                    self.pop_scope();
                    self.emit(Opcode::JMP, vec![self.lbl(end)]);
                    self.place_label(next);
                }
                if let Some(body) = else_body {
                    self.push_scope();
                    self.compile_block(body)?;
                    self.pop_scope();
                }
                self.place_label(end);
                Ok(())
            }
            Stmt::While { cond, body } => {
                let top = self.new_label();
                let end = self.new_label();
                self.place_label(top);
                let c = self.compile_expr(cond)?;
                self.emit(Opcode::JZ, vec![reg(c.reg), self.lbl(end)]);
                self.free(c.reg);
                self.push_scope();
                self.loop_ends.push(end);
                self.compile_block(body)?;
                self.loop_ends.pop();
                self.pop_scope();
                self.emit(Opcode::JMP, vec![self.lbl(top)]);
                self.place_label(end);
                Ok(())
            }
            Stmt::Repeat { body, cond } => {
                let top = self.new_label();
                let end = self.new_label();
                self.place_label(top);
                self.push_scope();
                self.loop_ends.push(end);
                self.compile_block(body)?;
                self.loop_ends.pop();
                self.pop_scope();
                let c = self.compile_expr(cond)?;
                self.emit(Opcode::JZ, vec![reg(c.reg), self.lbl(top)]);
                self.free(c.reg);
                self.place_label(end);
                Ok(())
            }
            Stmt::ForNum {
                var,
                from,
                to,
                step,
                body,
            } => {
                let step_val = match step {
                    Some(Expr::Number(n)) => *n as i64,
                    Some(_) => return Err("for step must be an integer constant".to_string()),
                    None => 1,
                };
                if step_val == 0 {
                    return Err("for step cannot be zero".to_string());
                }
                self.push_scope();
                let i_reg = self.alloc()?;
                let lim_reg = self.alloc()?;
                let f = self.compile_expr(from)?;
                self.emit(Opcode::MOV, vec![reg(i_reg), reg(f.reg)]);
                self.free(f.reg);
                let t = self.compile_expr(to)?;
                self.emit(Opcode::MOV, vec![reg(lim_reg), reg(t.reg)]);
                self.free(t.reg);
                self.declare_local(
                    var,
                    Value {
                        reg: i_reg,
                        kind: Kind::Num,
                    },
                );
                let top = self.new_label();
                let end = self.new_label();
                self.place_label(top);
                let c = self.alloc()?;
                if step_val > 0 {
                    self.emit(Opcode::LE, vec![reg(c), reg(i_reg), reg(lim_reg)]);
                } else {
                    self.emit(Opcode::GE, vec![reg(c), reg(i_reg), reg(lim_reg)]);
                }
                self.emit(Opcode::JZ, vec![reg(c), self.lbl(end)]);
                self.free(c);
                self.loop_ends.push(end);
                self.compile_block(body)?;
                self.loop_ends.pop();
                self.emit(Opcode::ADD, vec![reg(i_reg), reg(i_reg), imm(step_val)]);
                self.emit(Opcode::JMP, vec![self.lbl(top)]);
                self.place_label(end);
                self.pop_scope();
                Ok(())
            }
            Stmt::Return { values } => {
                if values.len() > 1 {
                    return Err("multiple return values are not supported".to_string());
                }
                if let Some(v) = values.first() {
                    let val = self.compile_expr(v)?;
                    self.emit(Opcode::MOV, vec![reg(REG_RETURN), reg(val.reg)]);
                    self.free(val.reg);
                } else {
                    self.emit(Opcode::MOV, vec![reg(REG_RETURN), imm(0)]);
                }
                if self.in_method {
                    self.emit(Opcode::HALT, vec![]);
                } else {
                    self.emit(Opcode::RET, vec![]);
                }
                Ok(())
            }
            Stmt::Break => {
                let end = self
                    .loop_ends
                    .last()
                    .copied()
                    .ok_or_else(|| "break outside a loop".to_string())?;
                self.emit(Opcode::JMP, vec![self.lbl(end)]);
                Ok(())
            }
        }
    }

    fn compile_block(&mut self, body: &[Stmt]) -> Result<(), String> {
        for stmt in body {
            self.compile_stmt(stmt)?;
        }
        Ok(())
    }

    fn compile_method(
        &mut self,
        name: &str,
        params: &[String],
        body: &[Stmt],
    ) -> Result<(), String> {
        if params.len() > MAX_PARAMS {
            return Err(format!(
                "method '{}' has too many parameters (max {})",
                name, MAX_PARAMS
            ));
        }
        self.in_method = true;
        self.push_scope();
        self.reg_used = RESERVED_REGS;
        let t = self.alloc()?;
        self.emit(
            Opcode::EQ,
            vec![reg(t), reg(REG_ARG_COUNT), imm(params.len() as i64)],
        );
        let rev = self.new_label();
        let body_lbl = self.new_label();
        self.emit(Opcode::JZ, vec![reg(t), self.lbl(rev)]);
        self.free(t);

        let off = self.alloc()?;
        let len = self.alloc()?;
        self.emit(
            Opcode::MOV,
            vec![reg(off), imm(crate::vm::ENTRY_ARGS_BASE as i64)],
        );
        for (i, p) in params.iter().enumerate() {
            let _ = i;
            self.emit(Opcode::LOAD, vec![reg(len), reg(off)]);
            let pr = self.alloc()?;
            self.emit(Opcode::MOV, vec![reg(pr), reg(off)]);
            self.declare_local(
                p,
                Value {
                    reg: pr,
                    kind: Kind::Str,
                },
            );
            self.emit(Opcode::ADD, vec![reg(off), reg(off), reg(len)]);
            self.emit(Opcode::ADD, vec![reg(off), reg(off), imm(8)]);
        }
        self.free(len);
        self.free(off);
        self.emit(Opcode::JMP, vec![self.lbl(body_lbl)]);

        self.place_label(rev);
        self.emit(Opcode::REVERT, vec![]);
        self.place_label(body_lbl);

        self.compile_block(body)?;
        self.emit(Opcode::HALT, vec![]);
        self.pop_scope();
        self.in_method = false;
        Ok(())
    }

    fn compile_function(
        &mut self,
        name: &str,
        params: &[String],
        body: &[Stmt],
    ) -> Result<(), String> {
        if params.len() > MAX_PARAMS {
            return Err(format!(
                "function '{}' has too many parameters (max {})",
                name, MAX_PARAMS
            ));
        }
        let info = self
            .funcs
            .get(name)
            .ok_or_else(|| format!("function '{}' missing", name))?;
        self.in_method = false;
        self.push_scope();
        self.reg_used = RESERVED_REGS | ((1u32 << params.len()) - 1);
        for (i, p) in params.iter().enumerate() {
            let kind = info.param_kinds.get(i).copied().unwrap_or(Kind::Num);
            self.declare_local(p, Value { reg: i as u8, kind });
        }
        self.compile_block(body)?;
        self.emit(Opcode::RET, vec![]);
        self.pop_scope();
        Ok(())
    }

    fn compile_expr(&mut self, expr: &Expr) -> Result<Value, String> {
        match expr {
            Expr::Number(n) => {
                let r = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(r), imm(*n as i64)]);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            Expr::Bool(b) => {
                let r = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(r), imm(if *b { 1 } else { 0 })]);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            Expr::Nil => {
                let r = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(r), imm(0)]);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            Expr::Str(bytes) => self.materialize_string(bytes),
            Expr::Var(name) => {
                let local = self
                    .lookup_local(name)
                    .ok_or_else(|| format!("undefined variable '{}'", name))?;
                let r = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(r), reg(local.reg)]);
                Ok(Value {
                    reg: r,
                    kind: local.kind,
                })
            }
            Expr::Unary { op, expr: inner } => self.compile_unary(*op, inner),
            Expr::Binary { op, lhs, rhs } => self.compile_binary(*op, lhs, rhs),
            Expr::Call { callee, args } => self.compile_call(callee, args),
            Expr::Field { .. } => Err("field access outside a call is not supported".to_string()),
        }
    }

    fn compile_unary(&mut self, op: UnOp, inner: &Expr) -> Result<Value, String> {
        let v = self.compile_expr(inner)?;
        match op {
            UnOp::Neg => {
                if v.kind != Kind::Num {
                    self.free(v.reg);
                    return Err("unary minus requires a number".to_string());
                }
                let r = self.alloc()?;
                self.emit(Opcode::SUB, vec![reg(r), imm(0), reg(v.reg)]);
                self.free(v.reg);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            UnOp::Not => {
                if v.kind != Kind::Num {
                    self.free(v.reg);
                    return Err("'not' requires a number".to_string());
                }
                let r = self.alloc()?;
                self.emit(Opcode::EQ, vec![reg(r), reg(v.reg), imm(0)]);
                self.free(v.reg);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            UnOp::Len => {
                if v.kind != Kind::Str {
                    self.free(v.reg);
                    return Err("'#' requires a string".to_string());
                }
                let r = self.alloc()?;
                self.emit(Opcode::LOAD, vec![reg(r), reg(v.reg)]);
                self.free(v.reg);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
        }
    }

    fn compile_binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr) -> Result<Value, String> {
        match op {
            BinOp::And => {
                let a = self.compile_expr(lhs)?;
                if a.kind != Kind::Num {
                    self.free(a.reg);
                    return Err("'and' requires numbers".to_string());
                }
                let done = self.new_label();
                let false_lbl = self.new_label();
                self.emit(Opcode::JZ, vec![reg(a.reg), self.lbl(false_lbl)]);
                let b = self.compile_expr(rhs)?;
                if b.kind != Kind::Num {
                    self.free(b.reg);
                    self.free(a.reg);
                    return Err("'and' requires numbers".to_string());
                }
                let r = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(r), reg(b.reg)]);
                self.emit(Opcode::JMP, vec![self.lbl(done)]);
                self.place_label(false_lbl);
                self.emit(Opcode::MOV, vec![reg(r), reg(a.reg)]);
                self.place_label(done);
                self.free(b.reg);
                self.free(a.reg);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            BinOp::Or => {
                let a = self.compile_expr(lhs)?;
                if a.kind != Kind::Num {
                    self.free(a.reg);
                    return Err("'or' requires numbers".to_string());
                }
                let done = self.new_label();
                let true_lbl = self.new_label();
                self.emit(Opcode::JNZ, vec![reg(a.reg), self.lbl(true_lbl)]);
                let b = self.compile_expr(rhs)?;
                if b.kind != Kind::Num {
                    self.free(b.reg);
                    self.free(a.reg);
                    return Err("'or' requires numbers".to_string());
                }
                let r = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(r), reg(b.reg)]);
                self.emit(Opcode::JMP, vec![self.lbl(done)]);
                self.place_label(true_lbl);
                self.emit(Opcode::MOV, vec![reg(r), reg(a.reg)]);
                self.place_label(done);
                self.free(b.reg);
                self.free(a.reg);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            BinOp::Eq | BinOp::Ne => {
                if let (Expr::Str(a), Expr::Str(b)) = (lhs, rhs) {
                    let r = self.alloc()?;
                    let result = if op == BinOp::Eq { a == b } else { a != b };
                    self.emit(Opcode::MOV, vec![reg(r), imm(if result { 1 } else { 0 })]);
                    return Ok(Value {
                        reg: r,
                        kind: Kind::Num,
                    });
                }
                let a = self.compile_expr(lhs)?;
                let b = self.compile_expr(rhs)?;
                if a.kind != Kind::Num || b.kind != Kind::Num {
                    self.free(b.reg);
                    self.free(a.reg);
                    return Err(
                        "string comparison is only supported for literal strings".to_string()
                    );
                }
                let r = self.alloc()?;
                let oc = if op == BinOp::Eq {
                    Opcode::EQ
                } else {
                    Opcode::NE
                };
                self.emit(oc, vec![reg(r), reg(a.reg), reg(b.reg)]);
                self.free(b.reg);
                self.free(a.reg);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            BinOp::Concat => self.compile_concat(lhs, rhs),
            _ => {
                let a = self.compile_expr(lhs)?;
                let b = self.compile_expr(rhs)?;
                if a.kind != Kind::Num || b.kind != Kind::Num {
                    self.free(b.reg);
                    self.free(a.reg);
                    return Err("operator requires number operands".to_string());
                }
                let r = self.alloc()?;
                let oc = match op {
                    BinOp::Add => Opcode::ADD,
                    BinOp::Sub => Opcode::SUB,
                    BinOp::Mul => Opcode::MUL,
                    BinOp::Div => Opcode::DIV,
                    BinOp::Mod => Opcode::MOD,
                    BinOp::Lt => Opcode::LT,
                    BinOp::Le => Opcode::LE,
                    BinOp::Gt => Opcode::GT,
                    BinOp::Ge => Opcode::GE,
                    BinOp::BitAnd => Opcode::AND,
                    BinOp::BitOr => Opcode::OR,
                    BinOp::BitXor => Opcode::XOR,
                    BinOp::Shl => Opcode::SHL,
                    BinOp::Shr => Opcode::SHR,
                    _ => unreachable!(),
                };
                self.emit(oc, vec![reg(r), reg(a.reg), reg(b.reg)]);
                self.free(b.reg);
                self.free(a.reg);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
        }
    }

    fn compile_concat(&mut self, lhs: &Expr, rhs: &Expr) -> Result<Value, String> {
        let a = self.compile_expr(lhs)?;
        let b = self.compile_expr(rhs)?;
        if a.kind != Kind::Str || b.kind != Kind::Str {
            self.free(b.reg);
            self.free(a.reg);
            return Err("'..' requires string operands".to_string());
        }
        let la = self.alloc()?;
        let lb = self.alloc()?;
        self.emit(Opcode::LOAD, vec![reg(la), reg(a.reg)]);
        self.emit(Opcode::LOAD, vec![reg(lb), reg(b.reg)]);
        let tot = self.alloc()?;
        let out = self.alloc()?;
        self.emit(Opcode::ADD, vec![reg(tot), reg(la), reg(lb)]);
        self.emit(Opcode::STORE, vec![reg(tot), reg(REG_SP)]);
        self.emit(Opcode::MOV, vec![reg(out), reg(REG_SP)]);
        let u = self.alloc()?;
        let v = self.alloc()?;
        self.emit(Opcode::MOV, vec![reg(u), reg(out)]);
        self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8)]);
        self.emit(Opcode::MOV, vec![reg(v), reg(a.reg)]);
        self.emit(Opcode::ADD, vec![reg(v), reg(v), imm(8)]);
        self.emit(Opcode::MEMCOPY, vec![reg(u), reg(v), reg(la)]);
        self.emit(Opcode::MOV, vec![reg(u), reg(out)]);
        self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8)]);
        self.emit(Opcode::ADD, vec![reg(u), reg(u), reg(la)]);
        self.emit(Opcode::MOV, vec![reg(v), reg(b.reg)]);
        self.emit(Opcode::ADD, vec![reg(v), reg(v), imm(8)]);
        self.emit(Opcode::MEMCOPY, vec![reg(u), reg(v), reg(lb)]);
        self.emit(Opcode::ADD, vec![reg(tot), reg(tot), imm(8)]);
        self.emit(Opcode::ADD, vec![reg(REG_SP), reg(REG_SP), reg(tot)]);
        self.free(v);
        self.free(u);
        self.free(tot);
        self.free(lb);
        self.free(la);
        self.free(b.reg);
        self.free(a.reg);
        Ok(Value {
            reg: out,
            kind: Kind::Str,
        })
    }

    fn compile_call(&mut self, callee: &Callee, args: &[Expr]) -> Result<Value, String> {
        match callee {
            Callee::Host { table, method } => self.compile_host(table, method, args),
            Callee::Name(name) => match name.as_str() {
                "tonumber" => self.compile_tonumber(args),
                "tostring" => self.compile_tostring(args),
                "emit" => self.compile_emit(args),
                "assert" => self.compile_assert(args),
                "error" => self.compile_error(args),
                _ => self.compile_call_function(name, args),
            },
        }
    }

    fn compile_host(&mut self, table: &str, method: &str, args: &[Expr]) -> Result<Value, String> {
        match (table, method) {
            ("storage", "get") => {
                let key = self.compile_expr(&args[0])?;
                if key.kind != Kind::Str {
                    self.free(key.reg);
                    return Err("storage.get requires a string key".to_string());
                }
                let t = self.alloc()?;
                self.emit(Opcode::SLOAD, vec![reg(t), reg(key.reg)]);
                let out = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(out), reg(REG_SP)]);
                self.emit(Opcode::STORE, vec![reg(t), reg(REG_SP)]);
                let u = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(u), reg(REG_SP)]);
                self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8)]);
                self.emit(Opcode::MEMCOPY, vec![reg(u), imm(0), reg(t)]);
                self.emit(Opcode::ADD, vec![reg(t), reg(t), imm(8)]);
                self.emit(Opcode::ADD, vec![reg(REG_SP), reg(REG_SP), reg(t)]);
                self.free(u);
                self.free(t);
                self.free(key.reg);
                Ok(Value {
                    reg: out,
                    kind: Kind::Str,
                })
            }
            ("storage", "set") => {
                let key = self.compile_expr(&args[0])?;
                let val = self.compile_expr(&args[1])?;
                if key.kind != Kind::Str {
                    self.free(val.reg);
                    self.free(key.reg);
                    return Err("storage.set requires a string key".to_string());
                }
                if val.kind == Kind::Str {
                    self.emit(Opcode::SSTORE, vec![reg(key.reg), reg(val.reg)]);
                    self.free(val.reg);
                } else {
                    let val_ref = self.alloc()?;
                    let t = self.alloc()?;
                    let u = self.alloc()?;
                    self.emit(Opcode::MOV, vec![reg(val_ref), reg(REG_SP)]);
                    self.emit(Opcode::MOV, vec![reg(t), imm(8)]);
                    self.emit(Opcode::STORE, vec![reg(t), reg(REG_SP)]);
                    self.emit(Opcode::MOV, vec![reg(u), reg(REG_SP)]);
                    self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8)]);
                    self.emit(Opcode::STORE, vec![reg(val.reg), reg(u)]);
                    self.emit(Opcode::MOV, vec![reg(t), imm(16)]);
                    self.emit(Opcode::ADD, vec![reg(REG_SP), reg(REG_SP), reg(t)]);
                    self.emit(Opcode::SSTORE, vec![reg(key.reg), reg(val_ref)]);
                    self.free(u);
                    self.free(t);
                    self.free(val_ref);
                    self.free(val.reg);
                }
                self.free(key.reg);
                let r = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(r), imm(0)]);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            ("storage", "delete") => {
                let key = self.compile_expr(&args[0])?;
                if key.kind != Kind::Str {
                    self.free(key.reg);
                    return Err("storage.delete requires a string key".to_string());
                }
                self.emit(Opcode::SDELETE, vec![reg(key.reg)]);
                self.free(key.reg);
                let r = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(r), imm(0)]);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            ("chain", "sender") => {
                let r = self.alloc()?;
                self.emit(Opcode::CALLER, vec![reg(r)]);
                Ok(Value {
                    reg: r,
                    kind: Kind::Str,
                })
            }
            ("chain", "address") => {
                let r = self.alloc()?;
                self.emit(Opcode::ADDRESS, vec![reg(r)]);
                Ok(Value {
                    reg: r,
                    kind: Kind::Str,
                })
            }
            ("chain", "balance") => {
                let r = self.alloc()?;
                self.emit(Opcode::BALANCE, vec![reg(r)]);
                Ok(Value {
                    reg: r,
                    kind: Kind::Num,
                })
            }
            ("crypto", "blake3") => {
                let s = self.compile_expr(&args[0])?;
                if s.kind != Kind::Str {
                    self.free(s.reg);
                    return Err("crypto.blake3 requires a string".to_string());
                }
                let l = self.alloc()?;
                let u = self.alloc()?;
                self.emit(Opcode::LOAD, vec![reg(l), reg(s.reg)]);
                self.emit(Opcode::MOV, vec![reg(u), reg(s.reg)]);
                self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8)]);
                let out = self.alloc()?;
                self.emit(Opcode::HASH, vec![reg(out), reg(u), reg(l)]);
                self.free(u);
                self.free(l);
                self.free(s.reg);
                Ok(Value {
                    reg: out,
                    kind: Kind::Num,
                })
            }
            _ => Err(format!("unknown host function '{}.{}'", table, method)),
        }
    }

    fn compile_tonumber(&mut self, args: &[Expr]) -> Result<Value, String> {
        let s = self.compile_expr(&args[0])?;
        let out = self.alloc()?;
        let l = self.alloc()?;
        let p = self.alloc()?;
        let i = self.alloc()?;
        let b = self.alloc()?;
        self.emit(Opcode::MOV, vec![reg(out), imm(0)]);
        self.emit(Opcode::MOV, vec![reg(i), imm(0)]);
        self.emit(Opcode::LOAD, vec![reg(l), reg(s.reg)]);
        self.emit(Opcode::MOV, vec![reg(p), reg(s.reg)]);
        self.emit(Opcode::ADD, vec![reg(p), reg(p), imm(8)]);

        let check_top = self.new_label();
        let parse = self.new_label();
        let numeric = self.new_label();
        let done = self.new_label();
        let parse_top = self.new_label();
        let invalid = self.new_label();

        self.place_label(check_top);
        let c = self.alloc()?;
        self.emit(Opcode::LT, vec![reg(c), reg(i), reg(l)]);
        self.emit(Opcode::JZ, vec![reg(c), self.lbl(parse)]);
        self.free(c);
        let t = self.alloc()?;
        self.emit(Opcode::ADD, vec![reg(t), reg(p), reg(i)]);
        self.emit(Opcode::LOAD, vec![reg(b), reg(t)]);
        self.free(t);
        let m = self.alloc()?;
        self.emit(Opcode::AND, vec![reg(b), reg(b), imm(0xFF)]);
        self.emit(Opcode::LT, vec![reg(m), reg(b), imm('0' as i64)]);
        self.emit(Opcode::JNZ, vec![reg(m), self.lbl(numeric)]);
        self.emit(Opcode::GT, vec![reg(m), reg(b), imm('9' as i64)]);
        self.emit(Opcode::JNZ, vec![reg(m), self.lbl(numeric)]);
        self.free(m);
        self.emit(Opcode::ADD, vec![reg(i), reg(i), imm(1)]);
        self.emit(Opcode::JMP, vec![self.lbl(check_top)]);

        self.place_label(parse);
        self.emit(Opcode::MOV, vec![reg(i), imm(0)]);
        self.emit(Opcode::MOV, vec![reg(out), imm(0)]);
        self.place_label(parse_top);
        let c2 = self.alloc()?;
        self.emit(Opcode::LT, vec![reg(c2), reg(i), reg(l)]);
        self.emit(Opcode::JZ, vec![reg(c2), self.lbl(done)]);
        self.free(c2);
        let t2 = self.alloc()?;
        self.emit(Opcode::ADD, vec![reg(t2), reg(p), reg(i)]);
        self.emit(Opcode::LOAD, vec![reg(b), reg(t2)]);
        self.free(t2);
        self.emit(Opcode::AND, vec![reg(b), reg(b), imm(0xFF)]);
        let d = self.alloc()?;
        self.emit(Opcode::SUB, vec![reg(d), reg(b), imm('0' as i64)]);
        self.emit(Opcode::MUL, vec![reg(out), reg(out), imm(10)]);
        self.emit(Opcode::ADD, vec![reg(out), reg(out), reg(d)]);
        self.free(d);
        self.emit(Opcode::ADD, vec![reg(i), reg(i), imm(1)]);
        self.emit(Opcode::JMP, vec![self.lbl(parse_top)]);

        self.place_label(numeric);
        let c3 = self.alloc()?;
        self.emit(Opcode::GE, vec![reg(c3), reg(l), imm(8)]);
        self.emit(Opcode::JZ, vec![reg(c3), self.lbl(invalid)]);
        self.free(c3);
        self.emit(Opcode::LOAD, vec![reg(out), reg(p)]);
        self.emit(Opcode::JMP, vec![self.lbl(done)]);

        self.place_label(invalid);
        self.emit(Opcode::MOV, vec![reg(out), imm(0)]);
        self.place_label(done);
        self.free(b);
        self.free(i);
        self.free(p);
        self.free(l);
        self.free(s.reg);
        Ok(Value {
            reg: out,
            kind: Kind::Num,
        })
    }

    fn compile_tostring(&mut self, args: &[Expr]) -> Result<Value, String> {
        let n = self.compile_expr(&args[0])?;
        let out = self.alloc()?;
        let t = self.alloc()?;
        let u = self.alloc()?;
        self.emit(Opcode::MOV, vec![reg(out), reg(REG_SP)]);
        self.emit(Opcode::MOV, vec![reg(t), imm(8)]);
        self.emit(Opcode::STORE, vec![reg(t), reg(REG_SP)]);
        self.emit(Opcode::MOV, vec![reg(u), reg(REG_SP)]);
        self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8)]);
        self.emit(Opcode::STORE, vec![reg(n.reg), reg(u)]);
        self.emit(Opcode::MOV, vec![reg(t), imm(16)]);
        self.emit(Opcode::ADD, vec![reg(REG_SP), reg(REG_SP), reg(t)]);
        self.free(u);
        self.free(t);
        self.free(n.reg);
        Ok(Value {
            reg: out,
            kind: Kind::Str,
        })
    }

    fn compile_emit(&mut self, args: &[Expr]) -> Result<Value, String> {
        let mut values = Vec::new();
        for arg in args {
            values.push(self.compile_expr(arg)?);
        }
        let base = self.alloc()?;
        let total = self.alloc()?;
        self.emit(Opcode::MOV, vec![reg(base), reg(REG_SP)]);
        self.emit(Opcode::MOV, vec![reg(total), imm(0)]);
        for v in values {
            if v.kind == Kind::Str {
                let l = self.alloc()?;
                self.emit(Opcode::LOAD, vec![reg(l), reg(v.reg)]);
                self.emit(Opcode::STORE, vec![reg(l), reg(REG_SP)]);
                self.emit(Opcode::ADD, vec![reg(total), reg(total), reg(l)]);
                self.emit(Opcode::ADD, vec![reg(total), reg(total), imm(8)]);
                let u = self.alloc()?;
                let s = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(u), reg(REG_SP)]);
                self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8)]);
                self.emit(Opcode::MOV, vec![reg(s), reg(v.reg)]);
                self.emit(Opcode::ADD, vec![reg(s), reg(s), imm(8)]);
                self.emit(Opcode::MEMCOPY, vec![reg(u), reg(s), reg(l)]);
                self.emit(Opcode::ADD, vec![reg(l), reg(l), imm(8)]);
                self.emit(Opcode::ADD, vec![reg(REG_SP), reg(REG_SP), reg(l)]);
                self.free(s);
                self.free(u);
                self.free(l);
            } else {
                let t = self.alloc()?;
                let u = self.alloc()?;
                self.emit(Opcode::MOV, vec![reg(t), imm(8)]);
                self.emit(Opcode::STORE, vec![reg(t), reg(REG_SP)]);
                self.emit(Opcode::MOV, vec![reg(u), reg(REG_SP)]);
                self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8)]);
                self.emit(Opcode::STORE, vec![reg(v.reg), reg(u)]);
                self.emit(Opcode::MOV, vec![reg(t), imm(16)]);
                self.emit(Opcode::ADD, vec![reg(REG_SP), reg(REG_SP), reg(t)]);
                self.emit(Opcode::ADD, vec![reg(total), reg(total), imm(16)]);
                self.free(u);
                self.free(t);
            }
            self.free(v.reg);
        }
        self.emit(Opcode::EMIT, vec![reg(base), reg(total)]);
        self.free(total);
        self.free(base);
        let r = self.alloc()?;
        self.emit(Opcode::MOV, vec![reg(r), imm(0)]);
        Ok(Value {
            reg: r,
            kind: Kind::Num,
        })
    }

    fn compile_assert(&mut self, args: &[Expr]) -> Result<Value, String> {
        let cond = self.compile_expr(&args[0])?;
        if let Some(m) = args.get(1) {
            let v = self.compile_expr(m)?;
            self.free(v.reg);
        }
        let c = self.alloc()?;
        self.emit(Opcode::EQ, vec![reg(c), reg(cond.reg), imm(0)]);
        let rev = self.new_label();
        let done = self.new_label();
        self.emit(Opcode::JNZ, vec![reg(c), self.lbl(rev)]);
        self.emit(Opcode::JMP, vec![self.lbl(done)]);
        self.place_label(rev);
        self.emit(Opcode::REVERT, vec![]);
        self.place_label(done);
        self.free(c);
        self.free(cond.reg);
        let r = self.alloc()?;
        self.emit(Opcode::MOV, vec![reg(r), imm(0)]);
        Ok(Value {
            reg: r,
            kind: Kind::Num,
        })
    }

    fn compile_error(&mut self, args: &[Expr]) -> Result<Value, String> {
        if let Some(m) = args.first() {
            let v = self.compile_expr(m)?;
            self.free(v.reg);
        }
        self.emit(Opcode::REVERT, vec![]);
        let r = self.alloc()?;
        self.emit(Opcode::MOV, vec![reg(r), imm(0)]);
        Ok(Value {
            reg: r,
            kind: Kind::Num,
        })
    }

    fn compile_call_function(&mut self, name: &str, args: &[Expr]) -> Result<Value, String> {
        let info = self
            .funcs
            .get(name)
            .ok_or_else(|| format!("call to undefined function '{}'", name))?
            .clone();
        let label = self.func_label_id(name);
        let argc = args.len();
        let mut compiled = Vec::new();
        for arg in args {
            compiled.push(self.compile_expr(arg)?);
        }
        let mut needs_shuffle = false;
        for (i, v) in compiled.iter().enumerate() {
            if v.reg != i as u8 {
                needs_shuffle = true;
                break;
            }
        }
        if needs_shuffle {
            for v in &compiled {
                self.emit(Opcode::PUSH, vec![reg(v.reg)]);
            }
            for i in (0..argc).rev() {
                self.emit(Opcode::POP, vec![reg(i as u8)]);
            }
        }
        let dst = self.alloc()?;
        self.emit(
            Opcode::CALL,
            vec![reg(dst), imm(argc as i64), self.lbl(label)],
        );
        for v in compiled.iter().rev() {
            self.free(v.reg);
        }
        Ok(Value {
            reg: dst,
            kind: info.return_kind,
        })
    }

    fn materialize_string(&mut self, bytes: &[u8]) -> Result<Value, String> {
        let out = self.alloc()?;
        let t = self.alloc()?;
        self.emit(Opcode::MOV, vec![reg(out), reg(REG_SP)]);
        self.emit(Opcode::MOV, vec![reg(t), imm(bytes.len() as i64)]);
        self.emit(Opcode::STORE, vec![reg(t), reg(REG_SP)]);
        let aligned = align8(8 + bytes.len()) as i64;
        self.emit(Opcode::MOV, vec![reg(t), imm(aligned)]);
        self.emit(Opcode::ADD, vec![reg(REG_SP), reg(REG_SP), reg(t)]);
        self.free(t);
        let chunks: Vec<u64> = bytes
            .chunks(8)
            .map(|ch| {
                let mut buf = [0u8; 8];
                buf[..ch.len()].copy_from_slice(ch);
                u64::from_le_bytes(buf)
            })
            .collect();
        for (i, chunk) in chunks.iter().enumerate() {
            let tc = self.alloc()?;
            let u = self.alloc()?;
            self.emit(Opcode::MOV, vec![reg(tc), imm(*chunk as i64)]);
            self.emit(Opcode::MOV, vec![reg(u), reg(out)]);
            self.emit(Opcode::ADD, vec![reg(u), reg(u), imm(8 + 8 * i as i64)]);
            self.emit(Opcode::STORE, vec![reg(tc), reg(u)]);
            self.free(u);
            self.free(tc);
        }
        Ok(Value {
            reg: out,
            kind: Kind::Str,
        })
    }

    fn alloc(&mut self) -> Result<u8, String> {
        for r in 0..MAX_GENERAL_REGS {
            if self.reg_used & (1 << r) == 0 {
                self.reg_used |= 1 << r;
                return Ok(r as u8);
            }
        }
        Err(
            "register allocation exhausted: too many live local variables or expression nesting"
                .to_string(),
        )
    }

    fn free(&mut self, r: u8) {
        self.reg_used &= !(1 << r);
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope { locals: Vec::new() });
    }

    fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            for local in scope.locals {
                self.free(local.1.reg);
            }
        }
    }

    fn declare_local(&mut self, name: &str, value: Value) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.locals.push((
                name.to_string(),
                Local {
                    reg: value.reg,
                    kind: value.kind,
                },
            ));
        }
    }

    fn lookup_local(&self, name: &str) -> Option<Local> {
        for scope in self.scopes.iter().rev() {
            for (n, local) in scope.locals.iter().rev() {
                if n == name {
                    return Some(*local);
                }
            }
        }
        None
    }

    fn emit(&mut self, opcode: Opcode, operands: Vec<Operand>) {
        self.instrs.push(Instruction { opcode, operands });
    }

    fn new_label(&mut self) -> usize {
        let l = self.label_counter;
        self.label_counter += 1;
        l
    }

    fn place_label(&mut self, id: usize) {
        self.label_pos.insert(id, self.instrs.len());
    }

    fn func_label_id(&mut self, name: &str) -> usize {
        if let Some(id) = self.func_labels.get(name) {
            return *id;
        }
        let id = self.new_label();
        self.func_labels.insert(name.to_string(), id);
        id
    }

    fn lbl(&self, id: usize) -> Operand {
        Operand::Label(id.to_string())
    }

    fn resolve_labels(&mut self) -> Result<(), String> {
        for inst in &mut self.instrs {
            for op in &mut inst.operands {
                if let Operand::Label(name) = op {
                    let id: usize = name
                        .parse()
                        .map_err(|_| "internal label error".to_string())?;
                    let pos = self.label_pos.get(&id).copied().ok_or_else(|| {
                        format!(
                            "label '{}' was never defined (function used before definition?)",
                            name
                        )
                    })?;
                    *op = Operand::Immediate(pos as i64);
                }
            }
        }
        Ok(())
    }
}

fn align8(n: usize) -> usize {
    (n + 7) & !7
}

fn reg(r: u8) -> Operand {
    Operand::Register(r)
}

fn imm(v: i64) -> Operand {
    Operand::Immediate(v)
}

fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Num => "number",
        Kind::Str => "string",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::bytecode::BytecodeParser;

    #[test]
    fn test_generate_counter() {
        let src = r#"
function increment()
    local c = tonumber(storage.get("count"))
    c = c + 1
    storage.set("count", c)
end
function get()
    return tonumber(storage.get("count"))
end
"#;
        let program = super::super::parser::parse(src).unwrap();
        let funcs = super::super::analyze::analyze(&program).unwrap();
        let instrs = generate(&program, &funcs).unwrap();
        let bytes = BytecodeParser::encode(&instrs);
        assert!(!bytes.is_empty());
        let decoded = BytecodeParser::decode(&bytes).unwrap();
        assert_eq!(decoded.len(), instrs.len());
    }

    #[test]
    fn test_generate_dispatcher_rejects_unknown_method() {
        let src = "function ping() return 1 end";
        let program = super::super::parser::parse(src).unwrap();
        let funcs = super::super::analyze::analyze(&program).unwrap();
        let instrs = generate(&program, &funcs).unwrap();
        assert!(instrs.iter().any(|i| i.opcode == Opcode::REVERT));
    }
}
