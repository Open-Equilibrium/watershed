use crate::units::cut;
use serde_json::Value;
use taffy::CalcHandle;
use taffy::style_helpers::{FromLength, FromPercent};

const MAX_LENGTH: f64 = 1e6;
const MAX_CALC_DEPTH: usize = 32;
const CALC_BITS: u32 = 20;
const TAG_BITS: u32 = 3;

#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Linear { px: f32, share: Option<f32> },
    Min(Vec<Expr>),
    Max(Vec<Expr>),
    Sum(Vec<Expr>),
}

pub fn number(value: &Value) -> Option<f32> {
    let number = value.as_f64()?;
    Some(number.clamp(-MAX_LENGTH, MAX_LENGTH) as f32)
}

impl Expr {
    fn fixed(px: f32) -> Self {
        Self::Linear { px, share: None }
    }

    fn read(value: &Value, depth: usize) -> Option<Self> {
        if let Some(px) = number(value) {
            return Some(Self::fixed(px));
        }
        if let Some([px, percent]) = value.as_array().map(Vec::as_slice) {
            let (px, share) = (number(px)?, Some(number(percent)? / 100.0));
            return Some(Self::Linear { px, share });
        }
        let (name, args) = value.as_object()?.iter().next()?;
        let args = args.as_array().filter(|_| depth < MAX_CALC_DEPTH)?;
        let args: Option<Vec<_>> = args.iter().map(|arg| Self::read(arg, depth + 1)).collect();
        let args = args.filter(|args| !args.is_empty())?;
        match name.as_str() {
            "min" => Some(Self::Min(args)),
            "max" => Some(Self::Max(args)),
            "sum" => Some(Self::Sum(args)),
            _ => None,
        }
    }

    fn negated(self) -> Self {
        let each = |args: Vec<Self>| args.into_iter().map(Self::negated).collect();
        match self {
            Self::Linear { px, share } => Self::Linear {
                px: -px,
                share: share.map(|share| -share),
            },
            Self::Min(args) => Self::Max(each(args)),
            Self::Max(args) => Self::Min(each(args)),
            Self::Sum(args) => Self::Sum(each(args)),
        }
    }

    fn resolve(&self, basis: f32) -> f32 {
        let each = |args: &[Self], fold: fn(f32, f32) -> f32| {
            let all = args.iter().map(|arg| arg.resolve(basis));
            all.reduce(fold).unwrap_or(0.0)
        };
        match self {
            Self::Linear { px, share } => px + share.map_or(0.0, |share| share * basis),
            Self::Min(args) => each(args, f32::min),
            Self::Max(args) => each(args, f32::max),
            Self::Sum(args) => each(args, |sum, part| sum + part),
        }
    }
}

#[derive(Debug, Default)]
pub struct Calcs {
    owner: usize,
    held: Vec<Expr>,
}

impl Calcs {
    pub fn of(owner: usize) -> Self {
        let held = Vec::new();
        Self { owner, held }
    }

    fn keep(&mut self, expr: Expr) -> CalcHandle {
        self.held.push(expr);
        let place = (self.owner as u64) << CALC_BITS | self.held.len() as u64;
        CalcHandle::from_bits(place << TAG_BITS)
    }

    pub fn owner(handle: CalcHandle) -> usize {
        (handle.to_bits() >> (CALC_BITS + TAG_BITS)) as usize
    }

    fn place_of(handle: CalcHandle) -> Option<usize> {
        let place = (handle.to_bits() >> TAG_BITS) & ((1 << CALC_BITS) - 1);
        (place as usize).checked_sub(1)
    }

    fn at(&self, handle: CalcHandle) -> Option<&Expr> {
        self.held.get(Self::place_of(handle)?)
    }

    pub fn resolve(&self, handle: CalcHandle, basis: f32) -> f32 {
        let expr = self.at(handle);
        expr.map_or(0.0, |expr| cut(expr.resolve(basis)))
    }

    pub fn share(&self, handle: CalcHandle) -> Option<f32> {
        match self.at(handle)? {
            Expr::Linear { px: 0.0, share } => *share,
            _ => None,
        }
    }

    pub fn length<T: FromLength + FromPercent>(
        &mut self,
        value: &Value,
        calc: impl FnOnce(CalcHandle) -> T,
    ) -> Option<T> {
        self.place(Expr::read(value, 0)?, calc)
    }

    pub fn extent<T: FromLength + FromPercent>(
        &mut self,
        value: &Value,
        calc: impl FnOnce(CalcHandle) -> T,
    ) -> Option<T> {
        let expr = match Expr::read(value, 0)? {
            Expr::Linear { px, share: None } => Expr::fixed(px.max(0.0)),
            expr @ Expr::Linear {
                px: 0.0,
                share: Some(0.0..),
            } => expr,
            expr => Expr::Max(vec![Expr::fixed(0.0), expr]),
        };
        self.place(expr, calc)
    }

    fn rest(taken: &[Option<&Value>]) -> Expr {
        let whole = Expr::Linear {
            px: 0.0,
            share: Some(1.0),
        };
        let taken = taken.iter().flatten();
        let taken = taken.filter_map(|value| Some(Expr::read(value, 0)?.negated()));
        let rest = Expr::Sum(std::iter::once(whole).chain(taken).collect());
        Expr::Max(vec![Expr::fixed(0.0), rest])
    }

    pub fn fit(&mut self, taken: &[Option<&Value>]) -> CalcHandle {
        self.keep(Expr::Min(vec![Expr::fixed(0.0), Self::rest(taken)]))
    }

    pub fn fitted(&mut self, handle: CalcHandle, [least, most]: [f32; 2]) {
        let place = Self::place_of(handle).and_then(|at| self.held.get_mut(at));
        if let Some(Expr::Min(ends)) = place
            && let [top, Expr::Max(rest)] = ends.as_mut_slice()
            && let Some(bottom) = rest.first_mut()
        {
            (*top, *bottom) = (Expr::fixed(most), Expr::fixed(least));
        }
    }

    pub fn filled<T: FromLength + FromPercent>(
        &mut self,
        taken: &[Option<&Value>],
        calc: impl FnOnce(CalcHandle) -> T,
    ) -> Option<T> {
        self.place(Self::rest(taken), calc)
    }

    fn place<T: FromLength + FromPercent>(
        &mut self,
        expr: Expr,
        calc: impl FnOnce(CalcHandle) -> T,
    ) -> Option<T> {
        Some(match expr {
            Expr::Linear { px, share: None } => T::from_length(cut(px)),
            Expr::Linear {
                px: 0.0,
                share: Some(share),
            } if share == 0.0 || share == 1.0 => T::from_percent(share),
            _ if self.held.len() + 1 >= 1 << CALC_BITS => return None,
            expr => calc(self.keep(expr)),
        })
    }
}
