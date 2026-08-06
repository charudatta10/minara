use super::parser::{BinOp, Callee, Expr, Program, Stmt, UnOp};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Num,
    Str,
}

#[derive(Debug, Clone)]
pub struct FuncInfo {
    pub is_method: bool,
    pub params: Vec<String>,
    pub param_kinds: Vec<Kind>,
    pub return_kind: Kind,
}

#[derive(Debug, Clone)]
pub struct FunctionTable {
    pub functions: HashMap<String, FuncInfo>,
    pub order: Vec<String>,
}

impl FunctionTable {
    pub fn get(&self, name: &str) -> Option<&FuncInfo> {
        self.functions.get(name)
    }
}

type Env = HashMap<String, Option<Kind>>;

pub fn analyze(program: &Program) -> Result<FunctionTable, String> {
    let mut table = FunctionTable {
        functions: HashMap::new(),
        order: Vec::new(),
    };

    for stmt in &program.statements {
        match stmt {
            Stmt::Function { name, params, body } => {
                if table.functions.contains_key(name) {
                    return Err(format!("duplicate function '{}'", name));
                }
                table.order.push(name.clone());
                let mut env = Env::new();
                for p in params {
                    env.insert(p.clone(), Some(Kind::Str));
                }
                let mut analyzer = Analyzer { funcs: &table };
                let mut return_kind = Kind::Num;
                analyzer.analyze_block(body, &mut env, &mut return_kind)?;
                let param_kinds = vec![Kind::Str; params.len()];
                table.functions.insert(
                    name.clone(),
                    FuncInfo {
                        is_method: true,
                        params: params.clone(),
                        param_kinds,
                        return_kind,
                    },
                );
            }
            Stmt::LocalFunction { name, params, body } => {
                if table.functions.contains_key(name) {
                    return Err(format!("duplicate function '{}'", name));
                }
                table.order.push(name.clone());
                let mut env = Env::new();
                for p in params {
                    env.insert(p.clone(), None);
                }
                let mut analyzer = Analyzer { funcs: &table };
                let mut return_kind = Kind::Num;
                let param_kinds =
                    analyzer.analyze_internal(body, params, &mut env, &mut return_kind)?;
                table.functions.insert(
                    name.clone(),
                    FuncInfo {
                        is_method: false,
                        params: params.clone(),
                        param_kinds,
                        return_kind,
                    },
                );
            }
            _ => return Err("only function definitions are allowed at the top level".to_string()),
        }
    }

    Ok(table)
}

struct Analyzer<'a> {
    funcs: &'a FunctionTable,
}

impl<'a> Analyzer<'a> {
    fn analyze_internal(
        &mut self,
        body: &[Stmt],
        params: &[String],
        env: &mut Env,
        return_kind: &mut Kind,
    ) -> Result<Vec<Kind>, String> {
        self.analyze_block(body, env, return_kind)?;
        let param_kinds = params
            .iter()
            .map(|p| env.get(p).and_then(|k| *k).unwrap_or(Kind::Num))
            .collect();
        Ok(param_kinds)
    }

    fn analyze_block(
        &mut self,
        body: &[Stmt],
        env: &mut Env,
        return_kind: &mut Kind,
    ) -> Result<(), String> {
        for stmt in body {
            self.analyze_stmt(stmt, env, return_kind)?;
        }
        Ok(())
    }

    fn analyze_stmt(
        &mut self,
        stmt: &Stmt,
        env: &mut Env,
        return_kind: &mut Kind,
    ) -> Result<(), String> {
        match stmt {
            Stmt::LocalAssign { names, exprs } => {
                for (i, name) in names.iter().enumerate() {
                    let kind = match exprs.get(i) {
                        Some(e) => self.infer_expr(e, env)?,
                        None => Kind::Num,
                    };
                    env.insert(name.clone(), Some(kind));
                }
                Ok(())
            }
            Stmt::Assign { name, value } => {
                let value_kind = self.infer_expr(value, env)?;
                let existing = env.get(name).copied().flatten();
                match existing {
                    Some(k) if k != value_kind => Err(format!(
                        "variable '{}' used as both number and string",
                        name
                    )),
                    _ => {
                        env.insert(name.clone(), Some(value_kind));
                        Ok(())
                    }
                }
            }
            Stmt::Expression(expr) => {
                self.infer_expr(expr, env)?;
                Ok(())
            }
            Stmt::If { clauses, else_body } => {
                let snapshot = env.clone();
                let mut modified: HashMap<String, Option<Kind>> = HashMap::new();
                for (cond, body) in clauses {
                    let mut branch_env = snapshot.clone();
                    self.infer_expr(cond, &mut branch_env)?;
                    self.analyze_block(body, &mut branch_env, return_kind)?;
                    self.merge_modified(&mut modified, &branch_env, &snapshot);
                }
                if let Some(body) = else_body {
                    let mut branch_env = snapshot.clone();
                    self.analyze_block(body, &mut branch_env, return_kind)?;
                    self.merge_modified(&mut modified, &branch_env, &snapshot);
                }
                for (name, kind) in modified {
                    if let Some(existing) = env.get(&name).copied().flatten() {
                        match kind {
                            Some(k) if k != existing => {
                                env.insert(name.clone(), None);
                            }
                            Some(_) => {}
                            None => {
                                env.insert(name.clone(), None);
                            }
                        }
                    } else {
                        env.insert(name, kind);
                    }
                }
                Ok(())
            }
            Stmt::While { cond, body } => {
                let mut branch_env = env.clone();
                self.infer_expr(cond, &mut branch_env)?;
                self.analyze_block(body, &mut branch_env, return_kind)?;
                Ok(())
            }
            Stmt::Repeat { body, cond } => {
                let mut branch_env = env.clone();
                self.analyze_block(body, &mut branch_env, return_kind)?;
                self.infer_expr(cond, &mut branch_env)?;
                Ok(())
            }
            Stmt::ForNum {
                var,
                from,
                to,
                step,
                body,
            } => {
                self.infer_expr(from, env)?;
                self.infer_expr(to, env)?;
                if let Some(s) = step {
                    self.infer_expr(s, env)?;
                }
                let mut branch_env = env.clone();
                branch_env.insert(var.clone(), Some(Kind::Num));
                self.analyze_block(body, &mut branch_env, return_kind)?;
                Ok(())
            }
            Stmt::Return { values } => {
                if values.len() > 1 {
                    return Err("multiple return values are not supported".to_string());
                }
                if let Some(v) = values.first() {
                    *return_kind = self.infer_expr(v, env)?;
                } else {
                    *return_kind = Kind::Num;
                }
                Ok(())
            }
            Stmt::Break => Ok(()),
            Stmt::Function { .. } => {
                Err("nested function definitions are not supported; use local function".to_string())
            }
            Stmt::LocalFunction { .. } => {
                Err("local function definitions are only supported at the top level".to_string())
            }
        }
    }

    fn merge_modified(
        &self,
        modified: &mut HashMap<String, Option<Kind>>,
        branch_env: &Env,
        snapshot: &Env,
    ) {
        for (name, kind) in branch_env {
            if snapshot.get(name) != Some(kind) {
                let entry = modified.entry(name.clone()).or_insert(*kind);
                if *entry != *kind {
                    *entry = None;
                }
            }
        }
    }

    fn infer_expr(&mut self, expr: &Expr, env: &mut Env) -> Result<Kind, String> {
        match expr {
            Expr::Number(_) => Ok(Kind::Num),
            Expr::Bool(_) => Ok(Kind::Num),
            Expr::Nil => Ok(Kind::Num),
            Expr::Str(_) => Ok(Kind::Str),
            Expr::Var(name) => {
                let kind = env.get(name).copied().flatten().unwrap_or(Kind::Num);
                if env.get(name).copied().flatten().is_none() {
                    env.insert(name.clone(), Some(kind));
                }
                Ok(kind)
            }
            Expr::Field { .. } => Err("field access outside a call is not supported".to_string()),
            Expr::Unary { op, expr: inner } => match op {
                UnOp::Neg | UnOp::Not => {
                    self.use_var_kind(env, inner, Kind::Num)?;
                    Ok(Kind::Num)
                }
                UnOp::Len => {
                    self.use_var_kind(env, inner, Kind::Str)?;
                    Ok(Kind::Num)
                }
            },
            Expr::Binary { op, lhs, rhs } => self.infer_binary(*op, lhs, rhs, env),
            Expr::Call { callee, args } => self.infer_call(callee, args, env),
        }
    }

    fn infer_binary(
        &mut self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        env: &mut Env,
    ) -> Result<Kind, String> {
        match op {
            BinOp::Concat => {
                self.use_var_kind(env, lhs, Kind::Str)?;
                self.use_var_kind(env, rhs, Kind::Str)?;
                Ok(Kind::Str)
            }
            BinOp::Eq | BinOp::Ne => {
                let lk = self.infer_expr(lhs, env)?;
                let rk = self.infer_expr(rhs, env)?;
                if lk == Kind::Str && rk == Kind::Str {
                    let both_literals = matches!(lhs, Expr::Str(_)) && matches!(rhs, Expr::Str(_));
                    if !both_literals {
                        return Err(
                            "string equality is only supported for literal strings".to_string()
                        );
                    }
                } else if lk != rk {
                    return Err("cannot compare a number with a string".to_string());
                }
                Ok(Kind::Num)
            }
            _ => {
                self.use_var_kind(env, lhs, Kind::Num)?;
                self.use_var_kind(env, rhs, Kind::Num)?;
                Ok(Kind::Num)
            }
        }
    }

    fn use_var_kind(&mut self, env: &mut Env, expr: &Expr, want: Kind) -> Result<(), String> {
        if let Expr::Var(name) = expr {
            match env.get(name).copied().flatten() {
                None => {
                    env.insert(name.clone(), Some(want));
                    Ok(())
                }
                Some(k) if k == want => Ok(()),
                Some(k) => Err(format!(
                    "variable '{}' used as a {} but is a {}",
                    name,
                    kind_str(want),
                    kind_str(k)
                )),
            }
        } else {
            let got = self.infer_expr(expr, env)?;
            if got == want {
                Ok(())
            } else {
                Err("type mismatch in expression".to_string())
            }
        }
    }

    fn infer_call(
        &mut self,
        callee: &Callee,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<Kind, String> {
        match callee {
            Callee::Host { table, method } => match (table.as_str(), method.as_str()) {
                ("storage", "get") => {
                    self.expect_arg_kind(args, 0, Kind::Str, "storage.get", env)?;
                    Ok(Kind::Str)
                }
                ("storage", "set") => {
                    self.expect_arg_kind(args, 0, Kind::Str, "storage.set", env)?;
                    if let Some(v) = args.get(1) {
                        let k = self.infer_expr(v, env)?;
                        if k != Kind::Str && k != Kind::Num {
                            return Err("storage.set value must be a number or string".to_string());
                        }
                    } else {
                        return Err("storage.set requires a value argument".to_string());
                    }
                    Ok(Kind::Num)
                }
                ("storage", "delete") => {
                    self.expect_arg_kind(args, 0, Kind::Str, "storage.delete", env)?;
                    Ok(Kind::Num)
                }
                ("chain", "sender") | ("chain", "address") => {
                    if !args.is_empty() {
                        return Err(format!("{}.{} takes no arguments", table, method));
                    }
                    Ok(Kind::Str)
                }
                ("chain", "balance") => {
                    if !args.is_empty() {
                        return Err(format!("{}.{} takes no arguments", table, method));
                    }
                    Ok(Kind::Num)
                }
                ("crypto", "blake3") => {
                    self.expect_arg_kind(args, 0, Kind::Str, "crypto.blake3", env)?;
                    Ok(Kind::Num)
                }
                _ => Err(format!("unknown host function '{}.{}'", table, method)),
            },
            Callee::Name(name) => match name.as_str() {
                "tonumber" => {
                    self.expect_arg_kind(args, 0, Kind::Str, "tonumber", env)?;
                    Ok(Kind::Num)
                }
                "tostring" => {
                    self.expect_arg_kind(args, 0, Kind::Num, "tostring", env)?;
                    Ok(Kind::Str)
                }
                "emit" => {
                    self.expect_arg_kind(args, 0, Kind::Str, "emit", env)?;
                    for v in args.iter().skip(1) {
                        let k = self.infer_expr(v, env)?;
                        if k != Kind::Str && k != Kind::Num {
                            return Err("emit values must be numbers or strings".to_string());
                        }
                    }
                    Ok(Kind::Num)
                }
                "assert" => {
                    self.expect_arg_kind(args, 0, Kind::Num, "assert", env)?;
                    if let Some(m) = args.get(1) {
                        let k = self.infer_expr(m, env)?;
                        if k != Kind::Str {
                            return Err("assert message must be a string".to_string());
                        }
                    }
                    Ok(Kind::Num)
                }
                "error" => {
                    if let Some(m) = args.first() {
                        let k = self.infer_expr(m, env)?;
                        if k != Kind::Str {
                            return Err("error message must be a string".to_string());
                        }
                    }
                    Ok(Kind::Num)
                }
                _ => {
                    let info = self
                        .funcs
                        .get(name)
                        .ok_or_else(|| format!("call to undefined function '{}'", name))?;
                    if info.is_method {
                        return Err(format!(
                            "internal calls to public methods are not allowed ('{}')",
                            name
                        ));
                    }
                    if args.len() != info.params.len() {
                        return Err(format!(
                            "function '{}' expects {} arguments, got {}",
                            name,
                            info.params.len(),
                            args.len()
                        ));
                    }
                    for (i, arg) in args.iter().enumerate() {
                        let want = info.param_kinds[i];
                        if let Expr::Var(v) = arg {
                            let _ = v;
                        }
                        let got = self.infer_expr(arg, env)?;
                        if got != want {
                            return Err(format!(
                                "argument {} of '{}' must be a {}",
                                i + 1,
                                name,
                                kind_str(want)
                            ));
                        }
                    }
                    Ok(info.return_kind)
                }
            },
        }
    }

    fn expect_arg_kind(
        &mut self,
        args: &[Expr],
        index: usize,
        want: Kind,
        fname: &str,
        env: &mut Env,
    ) -> Result<(), String> {
        match args.get(index) {
            Some(arg) => {
                let got = self.infer_expr(arg, env)?;
                if got == want {
                    Ok(())
                } else {
                    Err(format!(
                        "argument {} of '{}' must be a {}",
                        index + 1,
                        fname,
                        kind_str(want)
                    ))
                }
            }
            None => Err(format!(
                "'{}' requires at least {} argument(s)",
                fname,
                index + 1
            )),
        }
    }
}

fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Num => "number",
        Kind::Str => "string",
    }
}

#[cfg(test)]
mod tests {
    use super::super::parser::parse;
    use super::*;

    #[test]
    fn test_analyze_counter() {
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
        let program = parse(src).unwrap();
        let table = analyze(&program).unwrap();
        assert_eq!(table.get("get").unwrap().return_kind, Kind::Num);
        assert_eq!(table.get("increment").unwrap().return_kind, Kind::Num);
    }

    #[test]
    fn test_analyze_string_return() {
        let src = r#"
local function upper_name()
    return "hi"
end
function get()
    return upper_name()
end
"#;
        let program = parse(src).unwrap();
        let table = analyze(&program).unwrap();
        assert_eq!(table.get("get").unwrap().return_kind, Kind::Str);
        assert_eq!(table.get("upper_name").unwrap().return_kind, Kind::Str);
    }

    #[test]
    fn test_analyze_param_kinds() {
        let src = r#"
local function double(n)
    return n * 2
end
function run(x)
    return double(tonumber(x))
end
"#;
        let program = parse(src).unwrap();
        let table = analyze(&program).unwrap();
        assert_eq!(table.get("double").unwrap().param_kinds, vec![Kind::Num]);
        assert_eq!(table.get("double").unwrap().return_kind, Kind::Num);
    }

    #[test]
    fn test_analyze_type_error() {
        let src = r#"
function run(x)
    return x * 2
end
"#;
        let program = parse(src).unwrap();
        assert!(analyze(&program).is_err());
    }
}
