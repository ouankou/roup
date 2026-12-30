use crate::host::ast::*;
use std::fmt;

pub struct CanonicalDisplay<'a> {
    expression: &'a Expr,
    language: HostLanguage,
}

impl Expr {
    pub fn canonical(&self, language: HostLanguage) -> CanonicalDisplay<'_> {
        CanonicalDisplay {
            expression: self,
            language,
        }
    }
}

impl Initializer {
    pub fn canonical(&self, language: HostLanguage) -> impl fmt::Display + '_ {
        fmt::from_fn(move |f| Renderer::new(language).initializer(f, self))
    }
}

impl InitializerList {
    pub fn canonical(&self, language: HostLanguage) -> impl fmt::Display + '_ {
        fmt::from_fn(move |f| Renderer::new(language).initializer_list(f, self))
    }
}

impl fmt::Display for CanonicalDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Renderer::new(self.language).expression(f, self.expression, 0)
    }
}

pub(super) struct Renderer {
    pub(super) language: HostLanguage,
}

impl Renderer {
    pub(super) const fn new(language: HostLanguage) -> Self {
        Self { language }
    }

    pub(super) fn expression(
        &self,
        f: &mut fmt::Formatter<'_>,
        expression: &Expr,
        parent: u8,
    ) -> fmt::Result {
        let own = self.precedence(expression);
        let needs_parentheses = own < parent;
        if needs_parentheses {
            f.write_str("(")?;
        }
        match &expression.kind {
            ExprKind::Literal(literal) => self.literal(f, literal)?,
            ExprKind::Name(name) => self.qualified_name(f, name)?,
            ExprKind::This => f.write_str("this")?,
            ExprKind::Sizeof(operand) => {
                f.write_str("sizeof")?;
                self.type_operand(f, operand)?;
            }
            ExprKind::SizeofPack(pack) => write!(f, "sizeof...({pack})")?,
            ExprKind::Alignof { operator, operand } => {
                f.write_str(match (operator, self.language) {
                    (AlignofOperator::Preferred, _) => "__alignof__",
                    // C has `alignof` only since C23, but `_Alignof` before, too.
                    (AlignofOperator::Required, HostLanguage::C) => "_Alignof",
                    (AlignofOperator::Required, _) => "alignof",
                })?;
                self.type_operand(f, operand)?;
            }
            ExprKind::Noexcept(operand) => {
                f.write_str("noexcept(")?;
                self.expression(f, operand, 0)?;
                f.write_str(")")?;
            }
            ExprKind::GenericSelection {
                controlling,
                associations,
            } => {
                f.write_str("_Generic(")?;
                self.expression(f, controlling, 2)?;
                for association in associations {
                    match &association.type_name {
                        Some(type_name) => write!(f, ", {type_name}: ")?,
                        None => f.write_str(", default: ")?,
                    }
                    self.expression(f, &association.value, 2)?;
                }
                f.write_str(")")?;
            }
            ExprKind::Parenthesized(inner) => {
                f.write_str("(")?;
                self.expression(f, inner, 0)?;
                f.write_str(")")?;
            }
            ExprKind::Cast {
                style: CastStyle::Parenthesized,
                type_name,
                operand,
            } => {
                write!(f, "({type_name})")?;
                self.expression(f, operand, 90)?;
            }
            ExprKind::Cast {
                style,
                type_name,
                operand,
            } => {
                write!(f, "{}<{type_name}>(", named_cast(*style))?;
                self.expression(f, operand, 0)?;
                f.write_str(")")?;
            }
            ExprKind::Construct {
                type_name,
                arguments,
            } => {
                self.constructed_type(f, type_name)?;
                match arguments {
                    ConstructorArguments::Parenthesized(arguments) => {
                        f.write_str("(")?;
                        self.list(f, arguments, |f, argument| self.expression(f, argument, 2))?;
                        f.write_str(")")?;
                    }
                    ConstructorArguments::Braced(list) => self.initializer_list(f, list)?,
                }
            }
            ExprKind::CompoundLiteral {
                type_name,
                initializer,
            } => {
                write!(f, "({type_name})")?;
                self.initializer_list(f, initializer)?;
            }
            ExprKind::Unary { op, operand } => {
                f.write_str(self.unary_operator(*op))?;
                self.expression(f, operand, self.unary_precedence(*op))?;
            }
            ExprKind::FortranDefinedUnary { operator, operand } => {
                write!(f, ".{operator}. ")?;
                self.expression(f, operand, 17)?;
            }
            ExprKind::Binary { op, left, right } => {
                let precedence = self.binary_precedence(*op);
                if *op == BinaryOp::Power {
                    self.expression(f, left, precedence + 1)?;
                    write!(f, " {} ", self.binary_operator(*op))?;
                    self.expression(f, right, precedence)?;
                } else {
                    self.expression(f, left, precedence)?;
                    let operator = self.binary_operator(*op);
                    match op {
                        BinaryOp::MemberPointerDot | BinaryOp::MemberPointerArrow => {
                            f.write_str(operator)?;
                        }
                        _ => write!(f, " {operator} ")?,
                    }
                    self.expression(f, right, precedence + 1)?;
                }
            }
            ExprKind::FortranDefinedBinary {
                operator,
                left,
                right,
            } => {
                self.expression(f, left, 1)?;
                write!(f, " .{operator}. ")?;
                self.expression(f, right, 2)?;
            }
            ExprKind::Conditional {
                condition,
                then_expr,
                else_expr,
            } => {
                self.expression(f, condition, 4)?;
                f.write_str(" ? ")?;
                self.expression(f, then_expr, 0)?;
                f.write_str(" : ")?;
                self.expression(f, else_expr, 2)?;
            }
            ExprKind::Assignment { op, target, value } => {
                self.expression(f, target, 3)?;
                write!(f, " {} ", assignment_operator(*op))?;
                self.expression(f, value, 2)?;
            }
            ExprKind::Call { callee, arguments } => {
                self.expression(f, callee, 100)?;
                f.write_str("(")?;
                self.list(f, arguments, |f, argument| self.expression(f, argument, 2))?;
                f.write_str(")")?;
            }
            ExprKind::Subscript { base, subscript } => {
                self.expression(f, base, 100)?;
                f.write_str("[")?;
                self.subscript(f, subscript)?;
                f.write_str("]")?;
            }
            ExprKind::Member {
                base,
                access,
                member,
            } => {
                self.expression(f, base, 100)?;
                f.write_str(match access {
                    MemberAccess::Dot => ".",
                    MemberAccess::Arrow => "->",
                    MemberAccess::FortranComponent => "%",
                })?;
                self.qualified_name(f, member)?;
            }
            ExprKind::Postfix { op, operand } => {
                self.expression(f, operand, 100)?;
                f.write_str(match op {
                    PostfixOp::Increment => "++",
                    PostfixOp::Decrement => "--",
                })?;
            }
            ExprKind::FortranApply {
                designator,
                arguments,
            } => {
                self.expression(f, designator, 100)?;
                f.write_str("(")?;
                self.list(f, arguments, |f, argument| match argument {
                    FortranArgument::Positional(value) => self.expression(f, value, 0),
                    FortranArgument::Keyword { name, value } => {
                        write!(f, "{name}=")?;
                        self.expression(f, value, 0)
                    }
                    FortranArgument::Section(section) => self.section(f, section),
                })?;
                f.write_str(")")?;
            }
        }
        if needs_parentheses {
            f.write_str(")")?;
        }
        Ok(())
    }

    fn initializer(&self, f: &mut fmt::Formatter<'_>, initializer: &Initializer) -> fmt::Result {
        match initializer {
            Initializer::Expression(value) => self.expression(f, value, 2),
            Initializer::List(list) => self.initializer_list(f, list),
        }
    }

    fn initializer_list(&self, f: &mut fmt::Formatter<'_>, list: &InitializerList) -> fmt::Result {
        f.write_str("{")?;
        self.list(f, &list.elements, |f, element| {
            for designator in &element.designators {
                match designator {
                    Designator::Member(name) => write!(f, ".{name}")?,
                    Designator::Index(index) => {
                        f.write_str("[")?;
                        self.expression(f, index, 3)?;
                        f.write_str("]")?;
                    }
                }
            }
            if !element.designators.is_empty() {
                f.write_str(" = ")?;
            }
            self.initializer(f, &element.value)
        })?;
        f.write_str("}")
    }

    fn literal(&self, f: &mut fmt::Formatter<'_>, literal: &Literal) -> fmt::Result {
        match literal {
            Literal::Boolean(value) => match self.language {
                HostLanguage::Fortran => f.write_str(if *value { ".true." } else { ".false." }),
                HostLanguage::C | HostLanguage::Cpp => {
                    f.write_str(if *value { "true" } else { "false" })
                }
            },
            Literal::NullPointer => f.write_str("nullptr"),
            Literal::Integer(value) => self.integer(f, value),
            Literal::Real(value) => self.real(f, value),
            Literal::Character(value) => {
                f.write_str(character_prefix(value.encoding))?;
                f.write_str("'")?;
                write_literal_code_unit(f, &value.code_unit, '\'')?;
                f.write_str("'")
            }
            Literal::String(value) => write!(f, "{value}"),
        }
    }

    fn integer(&self, f: &mut fmt::Formatter<'_>, literal: &IntegerLiteral) -> fmt::Result {
        match literal.base {
            IntegerBase::Binary => write!(f, "0b{:b}", literal.value)?,
            IntegerBase::Octal => write!(f, "0{:o}", literal.value)?,
            IntegerBase::Decimal => write!(f, "{}", literal.value)?,
            IntegerBase::Hexadecimal => write!(f, "0x{:x}", literal.value)?,
        }
        match &literal.suffix {
            IntegerSuffix::None => {}
            IntegerSuffix::C(suffix) => {
                if suffix.unsigned {
                    f.write_str("u")?;
                }
                f.write_str(match suffix.width {
                    CIntegerWidth::Default => "",
                    CIntegerWidth::Long => "l",
                    CIntegerWidth::LongLong => "ll",
                })?;
                if suffix.size_t {
                    f.write_str("z")?;
                }
            }
            IntegerSuffix::Fortran(kind) => {
                f.write_str("_")?;
                self.fortran_kind(f, kind)?;
            }
        }
        Ok(())
    }

    fn real(&self, f: &mut fmt::Formatter<'_>, literal: &RealLiteral) -> fmt::Result {
        let digits = literal.coefficient.to_string();
        let fractional_digits = literal.fractional_digits as usize;
        if fractional_digits == 0 {
            f.write_str(&digits)?;
            if literal.exponent.is_none() {
                f.write_str(".0")?;
            }
        } else if digits.len() <= fractional_digits {
            f.write_str("0.")?;
            for _ in 0..(fractional_digits - digits.len()) {
                f.write_str("0")?;
            }
            f.write_str(&digits)?;
        } else {
            let split = digits.len() - fractional_digits;
            f.write_str(&digits[..split])?;
            f.write_str(".")?;
            f.write_str(&digits[split..])?;
        }
        if let Some(exponent) = &literal.exponent {
            f.write_str(match exponent.kind {
                RealExponentKind::E => "e",
                RealExponentKind::D => "d",
            })?;
            if exponent.negative {
                f.write_str("-")?;
            }
            write!(f, "{}", exponent.magnitude)?;
        }
        match &literal.suffix {
            RealSuffix::C(CRealSuffix::Float) => f.write_str("f")?,
            RealSuffix::C(CRealSuffix::Double) => {}
            RealSuffix::C(CRealSuffix::LongDouble) => f.write_str("l")?,
            RealSuffix::Fortran(Some(kind)) => {
                f.write_str("_")?;
                self.fortran_kind(f, kind)?;
            }
            RealSuffix::Fortran(None) => {}
        }
        Ok(())
    }

    fn fortran_kind(&self, f: &mut fmt::Formatter<'_>, kind: &FortranKind) -> fmt::Result {
        match kind {
            FortranKind::Numeric(value) => write!(f, "{value}"),
            FortranKind::Named(name) => write!(f, "{name}"),
        }
    }

    fn subscript(&self, f: &mut fmt::Formatter<'_>, subscript: &Subscript) -> fmt::Result {
        match subscript {
            Subscript::Index(index) => self.expression(f, index, 0),
            Subscript::Section(section) => self.section(f, section),
        }
    }

    fn section(&self, f: &mut fmt::Formatter<'_>, section: &ArraySection) -> fmt::Result {
        if let Some(lower) = &section.lower {
            self.expression(f, lower, 0)?;
        }
        f.write_str(":")?;
        if let Some(upper) = &section.upper_or_length {
            self.expression(f, upper, 0)?;
        }
        if section.stride.is_some() {
            f.write_str(":")?;
            if let Some(stride) = &section.stride {
                self.expression(f, stride, 0)?;
            }
        }
        Ok(())
    }

    /// The operand of `sizeof`
    fn type_operand(&self, f: &mut fmt::Formatter<'_>, operand: &TypeOrExpression) -> fmt::Result {
        if let TypeOrExpression::Expression(expression) = operand
            && self.precedence(expression) >= 100
            && !matches!(expression.kind, ExprKind::Parenthesized(_))
        {
            // In parentheses it could be a type.
            f.write_str(" ")?;
            return self.expression(f, expression, 0);
        }
        f.write_str("(")?;
        self.type_or_expression(f, operand)?;
        f.write_str(")")
    }

    fn precedence(&self, expression: &Expr) -> u8 {
        match &expression.kind {
            ExprKind::Literal(_)
            | ExprKind::Name(_)
            | ExprKind::This
            | ExprKind::SizeofPack(_)
            | ExprKind::Noexcept(_)
            | ExprKind::GenericSelection { .. }
            | ExprKind::Parenthesized(_) => 110,
            ExprKind::Call { .. }
            | ExprKind::Subscript { .. }
            | ExprKind::Member { .. }
            | ExprKind::Postfix { .. }
            | ExprKind::Construct { .. }
            | ExprKind::CompoundLiteral { .. }
            | ExprKind::FortranApply { .. } => 100,
            ExprKind::Cast {
                style: CastStyle::Parenthesized,
                ..
            }
            | ExprKind::Sizeof(_)
            | ExprKind::Alignof { .. } => 90,
            ExprKind::Cast { .. } => 100,
            ExprKind::Unary { op, .. } => self.unary_precedence(*op),
            ExprKind::FortranDefinedUnary { .. } => 17,
            ExprKind::Binary { op, .. } => self.binary_precedence(*op),
            ExprKind::FortranDefinedBinary { .. } => 1,
            ExprKind::Conditional { .. } => 3,
            ExprKind::Assignment { .. } => 2,
        }
    }

    fn unary_precedence(&self, op: UnaryOp) -> u8 {
        match (self.language, op) {
            (HostLanguage::Fortran, UnaryOp::LogicalNot) => 7,
            (HostLanguage::Fortran, _) => 15,
            _ => 90,
        }
    }

    fn binary_precedence(&self, op: BinaryOp) -> u8 {
        match self.language {
            HostLanguage::C | HostLanguage::Cpp => match op {
                BinaryOp::Comma => 1,
                BinaryOp::LogicalOr => 4,
                BinaryOp::LogicalAnd => 6,
                BinaryOp::BitwiseOr => 8,
                BinaryOp::BitwiseXor => 10,
                BinaryOp::BitwiseAnd => 12,
                BinaryOp::Equal | BinaryOp::NotEqual => 14,
                BinaryOp::Less
                | BinaryOp::LessEqual
                | BinaryOp::Greater
                | BinaryOp::GreaterEqual => 16,
                BinaryOp::ThreeWay => 17,
                BinaryOp::ShiftLeft | BinaryOp::ShiftRight => 18,
                BinaryOp::Add | BinaryOp::Subtract => 20,
                BinaryOp::Multiply | BinaryOp::Divide | BinaryOp::Remainder => 22,
                BinaryOp::MemberPointerDot | BinaryOp::MemberPointerArrow => 24,
                BinaryOp::Power
                | BinaryOp::Concatenate
                | BinaryOp::LogicalEqv
                | BinaryOp::LogicalNeqv => 0,
            },
            HostLanguage::Fortran => match op {
                BinaryOp::LogicalEqv | BinaryOp::LogicalNeqv => 2,
                BinaryOp::LogicalOr => 4,
                BinaryOp::LogicalAnd => 6,
                BinaryOp::Equal
                | BinaryOp::NotEqual
                | BinaryOp::Less
                | BinaryOp::LessEqual
                | BinaryOp::Greater
                | BinaryOp::GreaterEqual => 8,
                BinaryOp::Concatenate => 10,
                BinaryOp::Add | BinaryOp::Subtract => 12,
                BinaryOp::Multiply | BinaryOp::Divide => 14,
                BinaryOp::Power => 16,
                BinaryOp::MemberPointerDot
                | BinaryOp::MemberPointerArrow
                | BinaryOp::Remainder
                | BinaryOp::ThreeWay
                | BinaryOp::ShiftLeft
                | BinaryOp::ShiftRight
                | BinaryOp::BitwiseAnd
                | BinaryOp::BitwiseXor
                | BinaryOp::BitwiseOr
                | BinaryOp::Comma => 0,
            },
        }
    }

    fn unary_operator(&self, op: UnaryOp) -> &'static str {
        match op {
            UnaryOp::Plus => "+",
            UnaryOp::Minus => "-",
            UnaryOp::LogicalNot if self.language == HostLanguage::Fortran => ".not. ",
            UnaryOp::LogicalNot => "!",
            UnaryOp::BitwiseNot => "~",
            UnaryOp::Dereference => "*",
            UnaryOp::AddressOf => "&",
            UnaryOp::PreIncrement => "++",
            UnaryOp::PreDecrement => "--",
        }
    }

    fn binary_operator(&self, op: BinaryOp) -> &'static str {
        match op {
            BinaryOp::MemberPointerDot => ".*",
            BinaryOp::MemberPointerArrow => "->*",
            BinaryOp::Power => "**",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "/",
            BinaryOp::Remainder => "%",
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Concatenate => "//",
            BinaryOp::ShiftLeft => "<<",
            BinaryOp::ShiftRight => ">>",
            BinaryOp::Less => "<",
            BinaryOp::LessEqual => "<=",
            BinaryOp::Greater => ">",
            BinaryOp::GreaterEqual => ">=",
            BinaryOp::ThreeWay => "<=>",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual if self.language == HostLanguage::Fortran => "/=",
            BinaryOp::NotEqual => "!=",
            BinaryOp::BitwiseAnd => "&",
            BinaryOp::BitwiseXor => "^",
            BinaryOp::BitwiseOr => "|",
            BinaryOp::LogicalAnd if self.language == HostLanguage::Fortran => ".and.",
            BinaryOp::LogicalAnd => "&&",
            BinaryOp::LogicalOr if self.language == HostLanguage::Fortran => ".or.",
            BinaryOp::LogicalOr => "||",
            BinaryOp::LogicalEqv => ".eqv.",
            BinaryOp::LogicalNeqv => ".neqv.",
            BinaryOp::Comma => ",",
        }
    }
}

fn named_cast(style: CastStyle) -> &'static str {
    match style {
        CastStyle::Parenthesized => "",
        CastStyle::Static => "static_cast",
        CastStyle::Dynamic => "dynamic_cast",
        CastStyle::Const => "const_cast",
        CastStyle::Reinterpret => "reinterpret_cast",
    }
}

fn assignment_operator(op: AssignmentOp) -> &'static str {
    match op {
        AssignmentOp::Assign => "=",
        AssignmentOp::AddAssign => "+=",
        AssignmentOp::SubtractAssign => "-=",
        AssignmentOp::MultiplyAssign => "*=",
        AssignmentOp::DivideAssign => "/=",
        AssignmentOp::RemainderAssign => "%=",
        AssignmentOp::ShiftLeftAssign => "<<=",
        AssignmentOp::ShiftRightAssign => ">>=",
        AssignmentOp::BitwiseAndAssign => "&=",
        AssignmentOp::BitwiseXorAssign => "^=",
        AssignmentOp::BitwiseOrAssign => "|=",
    }
}

fn character_prefix(encoding: CharacterEncoding) -> &'static str {
    match encoding {
        CharacterEncoding::Ordinary | CharacterEncoding::Fortran => "",
        CharacterEncoding::Utf8 => "u8",
        CharacterEncoding::Utf16 => "u",
        CharacterEncoding::Utf32 => "U",
        CharacterEncoding::Wide => "L",
    }
}

impl fmt::Display for StringLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.encoding == CharacterEncoding::Fortran {
            let delimiter = match self.delimiter {
                StringDelimiter::SingleQuote => '\'',
                StringDelimiter::DoubleQuote => '"',
            };
            write!(f, "{delimiter}")?;
            for unit in &self.code_units {
                let LiteralCodeUnit::Scalar(ch) = unit else {
                    return Err(fmt::Error);
                };
                if *ch == delimiter {
                    write!(f, "{delimiter}{delimiter}")?;
                } else {
                    write!(f, "{ch}")?;
                }
            }
            return write!(f, "{delimiter}");
        }
        f.write_str(character_prefix(self.encoding))?;
        f.write_str("\"")?;
        for (index, unit) in self.code_units.iter().enumerate() {
            write_literal_code_unit(f, unit, '"')?;
            if matches!(
                unit,
                LiteralCodeUnit::NumericEscape {
                    radix: LiteralEscapeRadix::Hexadecimal,
                    ..
                }
            ) && matches!(self.code_units.get(index + 1), Some(LiteralCodeUnit::Scalar(next)) if next.is_ascii_hexdigit())
            {
                f.write_str("\"\"")?;
            }
        }
        f.write_str("\"")
    }
}

fn write_escaped_c_char(f: &mut fmt::Formatter<'_>, value: char, delimiter: char) -> fmt::Result {
    match value {
        '\\' => f.write_str("\\\\"),
        '\n' => f.write_str("\\n"),
        '\r' => f.write_str("\\r"),
        '\t' => f.write_str("\\t"),
        // Use all three octal digits so a following decimal digit cannot be
        // absorbed into this escape when the canonical text is reparsed.
        '\0' => f.write_str("\\000"),
        '\u{7}' => f.write_str("\\a"),
        '\u{8}' => f.write_str("\\b"),
        '\u{b}' => f.write_str("\\v"),
        '\u{c}' => f.write_str("\\f"),
        ch if ch == delimiter => write!(f, "\\{ch}"),
        ch if ch.is_control() => write!(f, "\\u{:04x}", ch as u32),
        ch => write!(f, "{ch}"),
    }
}

fn write_literal_code_unit(
    f: &mut fmt::Formatter<'_>,
    unit: &LiteralCodeUnit,
    delimiter: char,
) -> fmt::Result {
    match unit {
        LiteralCodeUnit::Scalar(value) => write_escaped_c_char(f, *value, delimiter),
        LiteralCodeUnit::NumericEscape {
            radix: LiteralEscapeRadix::Octal,
            value,
        } => write!(f, "\\{value:03o}"),
        LiteralCodeUnit::NumericEscape {
            radix: LiteralEscapeRadix::Hexadecimal,
            value,
        } => write!(f, "\\x{value:x}"),
    }
}

#[cfg(test)]
mod tests {
    use crate::host::{HostLanguage, parse_expression};

    #[test]
    fn canonical_c_render_preserves_tree_semantics() {
        let parsed = parse_expression("a+(b*c)", HostLanguage::C).unwrap();
        assert_eq!(parsed.canonical(HostLanguage::C).to_string(), "a + (b * c)");
    }

    #[test]
    fn canonical_cpp_render_handles_full_postfix_chain() {
        let parsed = parse_expression("::ns::f(x)->member[1:4]", HostLanguage::Cpp).unwrap();
        assert_eq!(
            parsed.canonical(HostLanguage::Cpp).to_string(),
            "::ns::f(x)->member[1:4]"
        );
    }

    #[test]
    fn canonical_fortran_render_uses_language_operators() {
        let parsed =
            parse_expression(".not. a(1:n:2)%ready .or. .false.", HostLanguage::Fortran).unwrap();
        assert_eq!(
            parsed.canonical(HostLanguage::Fortran).to_string(),
            ".not. a(1:n:2)%ready .or. .false."
        );
    }

    #[test]
    fn rendering_round_trips_to_same_typed_tree_shape() {
        let first = parse_expression("x = y ? f(a, b[1:3]) : z", HostLanguage::Cpp).unwrap();
        let rendered = first.canonical(HostLanguage::Cpp).to_string();
        let second = parse_expression(&rendered, HostLanguage::Cpp).unwrap();
        assert_eq!(first.kind, second.kind);
    }

    #[test]
    fn canonical_rendering_is_idempotent_for_every_language() {
        let cases = [
            (HostLanguage::C, "value=flag?data[index+1]:call(-x,y)"),
            (
                HostLanguage::Cpp,
                "::ns::factory(obj.member)->values[lower:length]",
            ),
            (
                HostLanguage::Fortran,
                ".not.array(1:n:2,:)%ready.or..false.",
            ),
        ];

        for (language, source) in cases {
            let first = parse_expression(source, language).unwrap();
            let canonical = first.canonical(language).to_string();
            let second = parse_expression(&canonical, language).unwrap();
            assert_eq!(
                second.canonical(language).to_string(),
                canonical,
                "canonical rendering was unstable for {language:?}"
            );
        }
    }

    #[test]
    fn canonical_string_escaping_does_not_merge_adjacent_digits() {
        let first = parse_expression("\"\\0001\"", HostLanguage::C).unwrap();
        let canonical = first.canonical(HostLanguage::C).to_string();
        assert_eq!(canonical, "\"\\0001\"");
        let second = parse_expression(&canonical, HostLanguage::C).unwrap();
        assert_eq!(first.kind, second.kind);
    }

    #[test]
    fn canonical_render_preserves_non_unicode_numeric_code_units() {
        let parsed = parse_expression("'\\x110000'", HostLanguage::C).unwrap();
        let canonical = parsed.canonical(HostLanguage::C).to_string();
        assert_eq!(canonical, "'\\x110000'");
        let reparsed = parse_expression(&canonical, HostLanguage::C).unwrap();
        assert_eq!(parsed.kind, reparsed.kind);
    }
}
