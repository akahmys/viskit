//! Non-recursive arithmetic array expression filter (`Calculator`, ADR-0046).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Array, Association, Attributes, DataArray, ImageData, PolyData, UnstructuredGrid,
};

use crate::gather::scalar_as_f64;
use crate::{Error, Filter};

/// Evaluates an arithmetic expression over single-component point or cell arrays, writing an
/// `F64` result array onto the dataset (ADR-0046).
///
/// Supports `+`, `-`, `*`, `/`, `^`, unary `-`, parentheses, numeric literals, functions
/// (`abs`, `sqrt`, `sin`, `cos`) and array names. Uses a non-recursive shunting-yard parser
/// and RPN stack evaluator (CODING.md Rule 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calculator {
    association: Association,
    result_name: String,
    expression: String,
}

impl Calculator {
    /// Creates a calculator filter writing `result_name` onto `association` (`Point` or `Cell`).
    #[must_use]
    pub fn new(
        association: Association,
        result_name: impl Into<String>,
        expression: impl Into<String>,
    ) -> Self {
        Self { association, result_name: result_name.into(), expression: expression.into() }
    }
}

#[derive(Debug, Clone)]
enum Token {
    Num(f64),
    Ident(String),
    Op(Op),
    LParen,
    RParen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Neg,
    Abs,
    Sqrt,
    Sin,
    Cos,
}

impl Op {
    fn prec(self) -> u8 {
        match self {
            Self::Add | Self::Sub => 1,
            Self::Mul | Self::Div => 2,
            Self::Neg => 3,
            Self::Pow => 4,
            Self::Abs | Self::Sqrt | Self::Sin | Self::Cos => 5,
        }
    }

    fn is_right_assoc(self) -> bool {
        matches!(self, Self::Pow | Self::Neg)
    }
}

fn parse_symbol(b: u8, expect_unary: bool) -> Result<Token, Error> {
    match b {
        b'+' => Ok(Token::Op(Op::Add)),
        b'-' if expect_unary => Ok(Token::Op(Op::Neg)),
        b'-' => Ok(Token::Op(Op::Sub)),
        b'*' => Ok(Token::Op(Op::Mul)),
        b'/' => Ok(Token::Op(Op::Div)),
        b'^' => Ok(Token::Op(Op::Pow)),
        b'(' => Ok(Token::LParen),
        b')' => Ok(Token::RParen),
        other => {
            Err(Error::InvalidExpression(format!("unexpected character {:?}", char::from(other))))
        }
    }
}

fn tokenize(expr: &str) -> Result<Vec<Token>, Error> {
    let mut rest = expr;
    let mut tokens = Vec::new();
    let mut expect_unary = true;
    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let Some(&b) = rest.as_bytes().first() else { break };
        if b.is_ascii_digit() || b == b'.' {
            let len = rest.bytes().take_while(|c| c.is_ascii_digit() || *c == b'.').count();
            let (num, tail) = rest.split_at(len);
            let val: f64 = num
                .parse()
                .map_err(|_| Error::InvalidExpression(format!("invalid number {num:?}")))?;
            tokens.push(Token::Num(val));
            expect_unary = false;
            rest = tail;
        } else if b.is_ascii_alphabetic() || b == b'_' {
            let len = rest.bytes().take_while(|c| c.is_ascii_alphanumeric() || *c == b'_').count();
            let (word, tail) = rest.split_at(len);
            match word {
                "abs" => tokens.push(Token::Op(Op::Abs)),
                "sqrt" => tokens.push(Token::Op(Op::Sqrt)),
                "sin" => tokens.push(Token::Op(Op::Sin)),
                "cos" => tokens.push(Token::Op(Op::Cos)),
                _ => {
                    tokens.push(Token::Ident(word.to_owned()));
                    expect_unary = false;
                }
            }
            rest = tail;
        } else {
            let tok = parse_symbol(b, expect_unary)?;
            expect_unary = !matches!(tok, Token::RParen);
            tokens.push(tok);
            rest = &rest[1..];
        }
    }
    Ok(tokens)
}

#[derive(Clone)]
enum Instr {
    Const(f64),
    Load(usize),
    Op(Op),
}

fn resolve_slot(
    name: String,
    assoc: Association,
    attrs: &Attributes,
    array_indices: &mut Vec<usize>,
) -> Result<usize, Error> {
    let idx = attrs
        .arrays()
        .iter()
        .position(|a| a.name() == name)
        .ok_or_else(|| Error::MissingArray { association: assoc, name: name.clone() })?;
    if attrs.arrays()[idx].components() != 1 {
        return Err(Error::ScalarComponents { name, components: attrs.arrays()[idx].components() });
    }
    if let Some(pos) = array_indices.iter().position(|&k| k == idx) {
        Ok(pos)
    } else {
        let pos = array_indices.len();
        array_indices.push(idx);
        Ok(pos)
    }
}

fn compile(
    expr: &str,
    assoc: Association,
    attrs: &Attributes,
) -> Result<(Vec<Instr>, Vec<usize>), Error> {
    let tokens = tokenize(expr)?;
    let mut output: Vec<Instr> = Vec::new();
    let mut ops: Vec<Token> = Vec::new();
    let mut array_indices: Vec<usize> = Vec::new();

    for tok in tokens {
        match tok {
            Token::Num(v) => output.push(Instr::Const(v)),
            Token::Ident(name) => {
                let slot = resolve_slot(name, assoc, attrs, &mut array_indices)?;
                output.push(Instr::Load(slot));
            }
            Token::Op(op) => {
                while let Some(&Token::Op(top)) = ops.last() {
                    if top.prec() > op.prec() || (top.prec() == op.prec() && !op.is_right_assoc()) {
                        ops.pop();
                        output.push(Instr::Op(top));
                    } else {
                        break;
                    }
                }
                ops.push(Token::Op(op));
            }
            Token::LParen => ops.push(Token::LParen),
            Token::RParen => {
                while let Some(top) = ops.pop() {
                    match top {
                        Token::LParen => break,
                        Token::Op(op) => output.push(Instr::Op(op)),
                        Token::Num(_) | Token::Ident(_) | Token::RParen => {}
                    }
                }
            }
        }
    }
    while let Some(top) = ops.pop() {
        if let Token::Op(op) = top {
            output.push(Instr::Op(op));
        }
    }
    Ok((output, array_indices))
}

fn eval_rpn(program: &[Instr], arrays: &[&DataArray], elem: usize) -> f64 {
    let mut stack: Vec<f64> = Vec::with_capacity(16);
    for instr in program {
        match instr {
            Instr::Const(v) => stack.push(*v),
            Instr::Load(slot) => stack.push(scalar_as_f64(arrays[*slot], elem)),
            Instr::Op(op) => apply_op(*op, &mut stack),
        }
    }
    stack.pop().unwrap_or(0.0)
}

fn apply_op(op: Op, stack: &mut Vec<f64>) {
    match op {
        Op::Neg => {
            if let Some(a) = stack.pop() {
                stack.push(-a);
            }
        }
        Op::Abs => {
            if let Some(a) = stack.pop() {
                stack.push(a.abs());
            }
        }
        Op::Sqrt => {
            if let Some(a) = stack.pop() {
                stack.push(a.sqrt());
            }
        }
        Op::Sin => {
            if let Some(a) = stack.pop() {
                stack.push(a.sin());
            }
        }
        Op::Cos => {
            if let Some(a) = stack.pop() {
                stack.push(a.cos());
            }
        }
        Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow => {
            if let (Some(b), Some(a)) = (stack.pop(), stack.pop()) {
                let res = match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    Op::Div => a / b,
                    Op::Pow => a.powf(b),
                    Op::Neg | Op::Abs | Op::Sqrt | Op::Sin | Op::Cos => 0.0,
                };
                stack.push(res);
            }
        }
    }
}

fn eval_attributes(
    calc: &Calculator,
    attrs: &Attributes,
    n_tuples: usize,
) -> Result<Attributes, Error> {
    let (program, indices) = compile(&calc.expression, calc.association, attrs)?;
    let arrays: Vec<&DataArray> = indices.iter().map(|&i| attrs.arrays()[i].data()).collect();
    let values: Vec<f64> =
        (0..n_tuples).into_par_iter().map(|i| eval_rpn(&program, &arrays, i)).collect();
    let mut out = attrs.clone();
    out.push(Array::new(&calc.result_name, 1, DataArray::F64(Arc::from(values)))?);
    Ok(out)
}

impl Filter<ImageData> for Calculator {
    type Output = ImageData;

    fn execute(&self, input: &ImageData) -> Result<ImageData, Error> {
        let (pd, cd) = match self.association {
            Association::Point => (
                eval_attributes(self, input.point_data(), input.n_points())?,
                input.cell_data().clone(),
            ),
            Association::Cell => (
                input.point_data().clone(),
                eval_attributes(self, input.cell_data(), input.n_cells())?,
            ),
        };
        Ok(ImageData::new(input.dimensions(), input.origin(), input.spacing())?
            .with_point_data(pd)?
            .with_cell_data(cd)?
            .with_field_data(input.field_data().clone()))
    }
}

impl Filter<UnstructuredGrid> for Calculator {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let (pd, cd) = match self.association {
            Association::Point => (
                eval_attributes(self, input.point_data(), input.n_points())?,
                input.cell_data().clone(),
            ),
            Association::Cell => (
                input.point_data().clone(),
                eval_attributes(self, input.cell_data(), input.n_cells())?,
            ),
        };
        Ok(UnstructuredGrid::new(
            input.points().clone(),
            input.cells().clone(),
            Arc::from(input.types()),
        )?
        .with_point_data(pd)?
        .with_cell_data(cd)?
        .with_field_data(input.field_data().clone()))
    }
}

impl Filter<PolyData> for Calculator {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let (pd, cd) = match self.association {
            Association::Point => (
                eval_attributes(self, input.point_data(), input.n_points())?,
                input.cell_data().clone(),
            ),
            Association::Cell => (
                input.point_data().clone(),
                eval_attributes(self, input.cell_data(), input.n_cells())?,
            ),
        };
        Ok(PolyData::new(
            input.points().clone(),
            input.verts().clone(),
            input.lines().clone(),
            input.polys().clone(),
            input.strips().clone(),
        )?
        .with_point_data(pd)?
        .with_cell_data(cd)?
        .with_field_data(input.field_data().clone()))
    }
}
