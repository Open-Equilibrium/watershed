use crate::FieldKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldUse {
    Group,
    Sort,
    Filter,
    Sum,
    ChartGroup,
    OverTime,
    Watch,
    Condition,
    Set,
    Copy,
    Read,
    Fill,
    Write,
    Convert,
}

impl FieldKind {
    pub const ALL: [Self; 11] = [
        Self::Text,
        Self::Number,
        Self::Select,
        Self::Date,
        Self::Checkbox,
        Self::File,
        Self::Formula,
        Self::Button,
        Self::Link,
        Self::Agent,
        Self::Id,
    ];

    pub fn uses(self) -> &'static [FieldUse] {
        use FieldUse::*;
        match self {
            Self::Text | Self::Date => &[
                Group, Sort, Filter, ChartGroup, OverTime, Watch, Condition, Set, Copy, Read,
                Write, Convert,
            ],
            Self::Number => &[
                Group, Sort, Filter, Sum, OverTime, Watch, Condition, Set, Copy, Read, Write,
                Convert,
            ],
            Self::Select => &[
                Group, Sort, Filter, ChartGroup, OverTime, Watch, Condition, Set, Read, Fill,
                Write, Convert,
            ],
            Self::Checkbox => &[
                Group, Sort, Filter, ChartGroup, OverTime, Watch, Condition, Set, Copy, Read, Fill,
                Write, Convert,
            ],
            Self::File => &[Filter, OverTime, Watch, Condition, Write],
            Self::Formula => &[Group, Sort, Filter, Sum, Condition, Read],
            Self::Button => &[],
            Self::Link => &[Group, Filter, OverTime, Watch, Condition, Read, Write],
            Self::Agent => &[OverTime],
            Self::Id => &[Sort, Filter, Read],
        }
    }

    pub fn serves(self, wanted: FieldUse) -> bool {
        self.uses().contains(&wanted)
    }
}
