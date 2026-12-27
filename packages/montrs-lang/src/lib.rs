//! `montrs-lang` — declarative pipe language for `montrs-modeling`.

use montrs_modeling::{
    BoolOp, FaceSelector, PolyMesh, Vec3, bevel_faces, extrude_faces,
    face_normal, primitives, select_faces, solidify_mesh,
};
use std::collections::HashMap;

/// Errors produced while parsing or evaluating a pipe-language script.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LangError {
    #[error("syntax error on line {line}: {message}")]
    Syntax { line: usize, message: String },
    #[error("unknown operation `{name}` on line {line}")]
    UnknownOp { name: String, line: usize },
    #[error("unknown variable `{name}` on line {line}")]
    UnknownVar { name: String, line: usize },
    #[error("operation `{name}` is not implemented on line {line}")]
    Unsupported { name: String, line: usize },
    #[error("operation `{name}` failed on line {line}: {message}")]
    Eval {
        name: String,
        line: usize,
        message: String,
    },
}

/// Result of evaluating a pipe-language script.
#[derive(Debug, Clone)]
pub struct EvalResult {
    pub parts: Vec<(String, PolyMesh)>,
    pub last: String,
}

impl EvalResult {
    pub fn part(&self, name: &str) -> Option<&PolyMesh> {
        self.parts.iter().find(|(n, _)| n == name).map(|(_, m)| m)
    }

    pub fn last_mesh(&self) -> Option<&PolyMesh> {
        self.part(&self.last)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Num(f64),
    LParen,
    RParen,
    Comma,
    Pipe,
    Eq,
    LBracket,
    RBracket,
    End,
}

#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Num(f64),
    List(Vec<f64>),
    Ident(String),
    Call(Box<Call>),
}

#[derive(Debug, Clone, PartialEq)]
struct Call {
    name: String,
    args: Vec<Arg>,
    line: usize,
}

#[derive(Debug, Clone)]
enum Head {
    Call(Call),
    Var(String),
}

#[derive(Debug, Clone)]
struct Statement {
    name: String,
    head: Head,
    pipes: Vec<Call>,
}

fn syntax(line: usize, message: impl Into<String>) -> LangError {
    LangError::Syntax {
        line,
        message: message.into(),
    }
}

fn lex(src: &str, line: usize) -> Result<Vec<Token>, LangError> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '#' {
            break;
        }
        match c {
            '(' => {
                out.push(Token::LParen);
                i += 1;
            }
            ')' => {
                out.push(Token::RParen);
                i += 1;
            }
            ',' => {
                out.push(Token::Comma);
                i += 1;
            }
            '|' => {
                out.push(Token::Pipe);
                i += 1;
            }
            '=' => {
                out.push(Token::Eq);
                i += 1;
            }
            '[' => {
                out.push(Token::LBracket);
                i += 1;
            }
            ']' => {
                out.push(Token::RBracket);
                i += 1;
            }
            _ if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '_')
                {
                    i += 1;
                }
                out.push(Token::Ident(chars[start..i].iter().collect()));
            }
            _ if c.is_ascii_digit() || c == '.' || c == '-' || c == '+' => {
                let start = i;
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_digit() || chars[i] == '.')
                {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                let num = text.parse::<f64>().map_err(|_| {
                    syntax(line, format!("invalid number `{text}`"))
                })?;
                out.push(Token::Num(num));
            }
            _ => {
                return Err(syntax(
                    line,
                    format!("unexpected character `{c}`"),
                ));
            }
        }
    }
    out.push(Token::End);
    Ok(out)
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    line: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.toks[self.pos]
    }

    fn bump(&mut self) -> Token {
        let tok = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        tok
    }

    fn expect(&mut self, want: &Token, what: &str) -> Result<(), LangError> {
        if self.peek() == want {
            self.bump();
            Ok(())
        } else {
            Err(syntax(self.line, format!("expected {what}")))
        }
    }

    fn parse_statement(&mut self) -> Result<Statement, LangError> {
        let name = match self.bump() {
            Token::Ident(name) => name,
            _ => return Err(syntax(self.line, "expected part name")),
        };
        self.expect(&Token::Eq, "`=`")?;
        let head = match self.bump() {
            Token::Ident(name) => {
                if matches!(self.peek(), Token::LParen) {
                    Head::Call(self.parse_call(name)?)
                } else {
                    Head::Var(name)
                }
            }
            _ => {
                return Err(syntax(
                    self.line,
                    "expected primitive or variable",
                ));
            }
        };
        let mut pipes = Vec::new();
        while matches!(self.peek(), Token::Pipe) {
            self.bump();
            let name = match self.bump() {
                Token::Ident(name) => name,
                _ => {
                    return Err(syntax(
                        self.line,
                        "expected operation name after `|`",
                    ));
                }
            };
            pipes.push(self.parse_call(name)?);
        }
        if !matches!(self.peek(), Token::End) {
            return Err(syntax(self.line, "unexpected trailing tokens"));
        }
        Ok(Statement { name, head, pipes })
    }

    fn parse_call(&mut self, name: String) -> Result<Call, LangError> {
        self.expect(&Token::LParen, "`(`")?;
        let mut args = Vec::new();
        if matches!(self.peek(), Token::RParen) {
            self.bump();
            return Ok(Call {
                name,
                args,
                line: self.line,
            });
        }
        loop {
            args.push(self.parse_arg()?);
            match self.peek() {
                Token::Comma => {
                    self.bump();
                }
                Token::RParen => {
                    self.bump();
                    break;
                }
                _ => return Err(syntax(self.line, "expected `,` or `)`")),
            }
        }
        Ok(Call {
            name,
            args,
            line: self.line,
        })
    }

    fn parse_arg(&mut self) -> Result<Arg, LangError> {
        match self.bump() {
            Token::Num(n) => Ok(Arg::Num(n)),
            Token::Ident(s) => {
                if matches!(self.peek(), Token::LParen) {
                    let call = self.parse_call(s)?;
                    Ok(Arg::Call(Box::new(call)))
                } else {
                    Ok(Arg::Ident(s))
                }
            }
            Token::LBracket => {
                let mut nums = Vec::new();
                if matches!(self.peek(), Token::RBracket) {
                    self.bump();
                    return Ok(Arg::List(nums));
                }
                loop {
                    match self.bump() {
                        Token::Num(n) => nums.push(n),
                        _ => {
                            return Err(syntax(
                                self.line,
                                "expected number in list",
                            ));
                        }
                    }
                    match self.peek() {
                        Token::Comma => {
                            self.bump();
                        }
                        Token::RBracket => {
                            self.bump();
                            break;
                        }
                        _ => {
                            return Err(syntax(
                                self.line,
                                "expected `,` or `]`",
                            ));
                        }
                    }
                }
                Ok(Arg::List(nums))
            }
            _ => Err(syntax(self.line, "expected argument")),
        }
    }
}

fn num_args(call: &Call) -> Result<Vec<f64>, LangError> {
    let mut out = Vec::with_capacity(call.args.len());
    for arg in &call.args {
        match arg {
            Arg::Num(n) => out.push(*n),
            Arg::List(nums) => out.extend_from_slice(nums),
            Arg::Ident(_) | Arg::Call(_) => {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "expected numeric arguments".to_string(),
                });
            }
        }
    }
    Ok(out)
}

fn eval_primitive(call: &Call) -> Result<PolyMesh, LangError> {
    match call.name.as_str() {
        "box" => {
            let v = num_args(call)?;
            if v.len() != 3 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "box expects 3 arguments (x, y, z)".to_string(),
                });
            }
            Ok(primitives::box_mesh(v[0], v[1], v[2]))
        }
        "cyl" | "cylinder" => {
            let v = num_args(call)?;
            if v.len() != 2 && v.len() != 3 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "cyl expects 2 or 3 arguments".to_string(),
                });
            }
            let segments = if v.len() == 3 { v[2] as usize } else { 24 };
            Ok(primitives::cylinder_mesh(v[0], v[1], segments))
        }
        "sphere" => {
            let v = num_args(call)?;
            if v.len() != 1 && v.len() != 3 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "sphere expects 1 or 3 arguments".to_string(),
                });
            }
            let lon = if v.len() == 3 { v[1] as usize } else { 24 };
            let lat = if v.len() == 3 { v[2] as usize } else { 12 };
            Ok(primitives::sphere_mesh(v[0], lon, lat))
        }
        "tetra" | "tetrahedron" => Ok(primitives::tetrahedron_mesh()),
        "cut" | "union" | "intersect" | "difference" | "extrude" | "bevel"
        | "solidify" | "deform" | "subdiv" | "shell" | "loft" | "sweep"
        | "pattern_linear" | "pattern_radial" | "repair" | "decimate" => {
            Err(LangError::Unsupported {
                name: call.name.clone(),
                line: call.line,
            })
        }
        _ => Err(LangError::UnknownOp {
            name: call.name.clone(),
            line: call.line,
        }),
    }
}

fn parse_selector(arg: &Arg) -> Result<FaceSelector, String> {
    match arg {
        Arg::Ident(s) => match s.as_str() {
            "all" => Ok(FaceSelector::All),
            "top" => Ok(FaceSelector::Top),
            "bottom" => Ok(FaceSelector::Bottom),
            "front" => Ok(FaceSelector::Front),
            "back" => Ok(FaceSelector::Back),
            "left" => Ok(FaceSelector::Left),
            "right" => Ok(FaceSelector::Right),
            "sides" | "side" => Ok(FaceSelector::Sides),
            other => Err(format!("unknown selector `{other}`")),
        },
        Arg::Num(n) => Ok(FaceSelector::Op(*n as u32)),
        _ => Err("expected selector argument".to_string()),
    }
}

fn eval_tool_arg(call: &Call) -> Result<PolyMesh, LangError> {
    if call.args.len() != 1 {
        return Err(LangError::Eval {
            name: call.name.clone(),
            line: call.line,
            message: "boolean operation expects exactly one primitive argument"
                .to_string(),
        });
    }
    match &call.args[0] {
        Arg::Call(tool) => eval_primitive(tool),
        _ => Err(LangError::Eval {
            name: call.name.clone(),
            line: call.line,
            message: "boolean operation argument must be a primitive call"
                .to_string(),
        }),
    }
}

fn eval_op(call: &Call, mut mesh: PolyMesh) -> Result<PolyMesh, LangError> {
    match call.name.as_str() {
        "translate" | "at" => {
            let v = num_args(call)?;
            if v.len() != 3 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "translate expects 3 arguments (dx, dy, dz)"
                        .to_string(),
                });
            }
            mesh.translate(Vec3::new(v[0], v[1], v[2]));
            Ok(mesh)
        }
        "scale" => {
            let v = num_args(call)?;
            match v.as_slice() {
                [s] => mesh.scale(Vec3::splat(*s)),
                [x, y, z] => mesh.scale(Vec3::new(*x, *y, *z)),
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "scale expects 1 or 3 arguments".to_string(),
                    });
                }
            }
            Ok(mesh)
        }
        "mirror" => {
            let axis = match call.args.as_slice() {
                [Arg::Num(n)] if *n == 0.0 || *n == 1.0 || *n == 2.0 => {
                    *n as usize
                }
                [Arg::Ident(s)] => match s.as_str() {
                    "x" => 0,
                    "y" => 1,
                    "z" => 2,
                    _ => {
                        return Err(LangError::Eval {
                            name: call.name.clone(),
                            line: call.line,
                            message: "mirror axis must be x, y, or z"
                                .to_string(),
                        });
                    }
                },
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "mirror expects an axis".to_string(),
                    });
                }
            };
            mesh.mirror_axis(axis);
            Ok(mesh)
        }
        "array" => {
            let v = num_args(call)?;
            if v.len() != 4 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "array expects 4 arguments (count, dx, dy, dz)"
                        .to_string(),
                });
            }
            let count = v[0];
            if count < 1.0 || count.fract() != 0.0 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "array count must be a positive integer"
                        .to_string(),
                });
            }
            mesh.array_linear(count as usize, Vec3::new(v[1], v[2], v[3]));
            Ok(mesh)
        }
        "mat" => Ok(mesh),
        "cut" | "difference" => {
            let tool = eval_tool_arg(call)?;
            Ok(mesh.boolean(&tool, BoolOp::Difference, call.line as u32))
        }
        "union" | "add" => {
            let tool = eval_tool_arg(call)?;
            Ok(mesh.boolean(&tool, BoolOp::Union, call.line as u32))
        }
        "intersect" | "intersection" => {
            let tool = eval_tool_arg(call)?;
            Ok(mesh.boolean(&tool, BoolOp::Intersection, call.line as u32))
        }
        "extrude" => {
            if call.args.len() != 2 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "extrude expects (selector, depth)".to_string(),
                });
            }
            let selector =
                parse_selector(&call.args[0]).map_err(|message| {
                    LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message,
                    }
                })?;
            let depth = match &call.args[1] {
                Arg::Num(n) => *n,
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "extrude depth must be numeric".to_string(),
                    });
                }
            };
            let faces = select_faces(&mesh, &selector);
            if faces.is_empty() {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "extrude selector matched no faces".to_string(),
                });
            }
            let direction = face_normal(&mesh, faces[0]);
            extrude_faces(
                &mut mesh,
                &faces,
                direction,
                depth,
                call.line as u32,
            );
            Ok(mesh)
        }
        "solidify" => {
            if call.args.len() != 1 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "solidify expects a thickness".to_string(),
                });
            }
            let thickness = match &call.args[0] {
                Arg::Num(n) => *n,
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "solidify thickness must be numeric"
                            .to_string(),
                    });
                }
            };
            solidify_mesh(&mut mesh, thickness, false, call.line as u32);
            Ok(mesh)
        }
        "delete" | "remove" => {
            if call.args.len() != 1 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "delete expects a selector".to_string(),
                });
            }
            let selector =
                parse_selector(&call.args[0]).map_err(|message| {
                    LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message,
                    }
                })?;
            let faces = select_faces(&mesh, &selector);
            mesh.faces = mesh
                .faces
                .iter()
                .enumerate()
                .filter(|(i, _)| !faces.contains(i))
                .map(|(_, f)| f.clone())
                .collect();
            Ok(mesh)
        }
        "bevel" => {
            if call.args.len() != 2 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "bevel expects (selector, width)".to_string(),
                });
            }
            let selector =
                parse_selector(&call.args[0]).map_err(|message| {
                    LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message,
                    }
                })?;
            let width = match &call.args[1] {
                Arg::Num(n) => *n,
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "bevel width must be numeric".to_string(),
                    });
                }
            };
            let faces = select_faces(&mesh, &selector);
            if faces.is_empty() {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "bevel selector matched no faces".to_string(),
                });
            }
            bevel_faces(&mut mesh, &faces, width, call.line as u32);
            Ok(mesh)
        }
        "deform" | "subdiv" | "shell" | "loft" | "sweep" | "pattern_linear"
        | "pattern_radial" | "repair" | "decimate" => {
            Err(LangError::Unsupported {
                name: call.name.clone(),
                line: call.line,
            })
        }
        _ => Err(LangError::UnknownOp {
            name: call.name.clone(),
            line: call.line,
        }),
    }
}

/// Evaluate a pipe-language script into named meshes.
pub fn eval(source: &str) -> Result<EvalResult, LangError> {
    let mut env: HashMap<String, PolyMesh> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for (idx, raw) in source.lines().enumerate() {
        let line = idx + 1;
        let toks = lex(raw, line)?;
        if toks.len() == 1 && toks[0] == Token::End {
            continue;
        }
        let mut parser = Parser { toks, pos: 0, line };
        let stmt = parser.parse_statement()?;

        let mut mesh = match stmt.head {
            Head::Var(name) => env
                .get(&name)
                .cloned()
                .ok_or(LangError::UnknownVar { name, line })?,
            Head::Call(call) => eval_primitive(&call)?,
        };
        for pipe in stmt.pipes {
            mesh = eval_op(&pipe, mesh)?;
        }

        if !order.contains(&stmt.name) {
            order.push(stmt.name.clone());
        }
        env.insert(stmt.name, mesh);
    }

    let parts: Vec<(String, PolyMesh)> = order
        .iter()
        .filter_map(|name| env.get(name).map(|m| (name.clone(), m.clone())))
        .collect();
    let last = parts.last().map(|(n, _)| n.clone()).unwrap_or_default();
    Ok(EvalResult { parts, last })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_primitive_and_transform() {
        let result = eval("part = box(2, 4, 6) | translate(1, 2, 3)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.verts.len(), 8);
        assert!(mesh.verts.contains(&Vec3::new(0.0, 0.0, 0.0)));
    }

    #[test]
    fn evaluates_reference_and_mirror() {
        let src = "a = tetra()\nb = a | mirror(x)\n";
        let result = eval(src).unwrap();
        assert_eq!(result.parts.len(), 2);
        let b = result.part("b").unwrap();
        assert_eq!(b.verts.len(), 4);
        assert!(b.verts.iter().any(|v| v.x < 0.0));
        assert!(b.verts.iter().any(|v| v.x >= 0.0));
    }

    #[test]
    fn array_op_and_comments() {
        let src = "# a box pattern\nrow = box(1, 1, 1) | array(3, 2, 0, 0)\n";
        let result = eval(src).unwrap();
        assert_eq!(result.last_mesh().unwrap().faces.len(), 18);
    }

    #[test]
    fn reports_unknown_operations() {
        let err = eval("p = box(1, 1, 1) | frobnicate(2)").unwrap_err();
        assert!(matches!(err, LangError::UnknownOp { .. }));
    }

    #[test]
    fn evaluates_boolean_cut() {
        let src = "part = box(2, 2, 2) | cut(box(1, 1, 4))";
        let result = eval(src).unwrap();
        let mesh = result.last_mesh().unwrap();
        let volume = montrs_modeling::mesh_volume(mesh);
        assert!((volume - 6.0).abs() < 1e-6);
    }

    #[test]
    fn evaluates_union_and_intersection() {
        let union =
            eval("a = box(2, 2, 2)\nu = a | union(box(1, 1, 1))").unwrap();
        let union_volume =
            montrs_modeling::mesh_volume(union.last_mesh().unwrap());
        assert!((union_volume - 8.0).abs() < 1e-6);

        let inter =
            eval("a = box(2, 2, 2)\ni = a | intersect(box(1, 1, 1))").unwrap();
        let inter_volume =
            montrs_modeling::mesh_volume(inter.last_mesh().unwrap());
        assert!((inter_volume - 1.0).abs() < 1e-6);
    }

    #[test]
    fn boolean_argument_must_be_primitive_call() {
        let err = eval("p = box(1, 1, 1) | cut(0.5)").unwrap_err();
        assert!(matches!(err, LangError::Eval { .. }));
    }

    #[test]
    fn reports_syntax_errors_with_line() {
        let err = eval("p = box(1, 1").unwrap_err();
        assert!(matches!(err, LangError::Syntax { line: 1, .. }));
    }

    #[test]
    fn evaluates_extrude_selector() {
        let result = eval("p = box(2, 2, 2) | extrude(top, 2)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.verts.len(), 12);
        assert_eq!(mesh.faces.len(), 10);
        let volume = montrs_modeling::mesh_volume(mesh);
        assert!((volume - 16.0).abs() < 1e-6);
    }

    #[test]
    fn evaluates_solidify() {
        let result = eval("p = box(2, 2, 2) | solidify(0.2)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.verts.len(), 16);
        assert_eq!(mesh.faces.len(), 12);
    }

    #[test]
    fn evaluates_delete_selector() {
        let result = eval("p = box(2, 2, 2) | delete(top)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.faces.len(), 5);
    }

    #[test]
    fn evaluates_bevel_selector() {
        let result = eval("p = box(2, 2, 2) | bevel(top, 0.2)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.verts.len(), 12);
        assert_eq!(mesh.faces.len(), 10);
    }
}
