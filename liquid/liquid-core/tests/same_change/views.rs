use super::*;
use liquid_core::{
    Cell, Created, Filter, GroupUnit, Layout, Match, Mutation as M, Place, Sort, TabChange,
    TabSetup, Total,
};

pub fn views(repeated: &mut Repeated) {
    let Things {
        mut w,
        page,
        shown,
        below,
        table,
        projects,
        view,
        tab,
        joined,
        title,
        status,
        options,
        theirs,
        number,
        date,
        rows,
        ..
    } = Things::new();
    let their = common::option(&mut w, &projects, &theirs, "Waiting");
    let second = M::AddTab {
        page: page.clone(),
        view: view.clone(),
        after: Some(tab.clone()),
        setup: Box::new(TabSetup::of(Layout::Table)),
    };
    let Created::Tab(last) = created(&mut w, second) else {
        panic!("a Tab")
    };
    let on = || (page.clone(), view.clone(), tab.clone());
    let chosen = |at: usize| Cell::Select(options[at % 2].clone());
    let turns: Vec<(&str, Turn)> = vec![
        ("the same View renamed", {
            Box::new(|at, _| M::RenameView {
                page: page.clone(),
                view: view.clone(),
                title: format!("View {at}"),
            })
        }),
        ("the same Block moved", {
            Box::new(|at, _| M::MoveViews {
                page: page.clone(),
                first: shown.clone(),
                last: shown.clone(),
                after: one_of(at, [Some(below.clone()), None]),
            })
        }),
        ("a Tab added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Tab(tab))) => M::RemoveTab {
                    page: page.clone(),
                    view: view.clone(),
                    tab: tab.clone(),
                },
                _ => M::AddTab {
                    page: page.clone(),
                    view: view.clone(),
                    after: None,
                    setup: Box::new(TabSetup::of(Layout::Table)),
                },
            })
        }),
        ("the same Tab renamed", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let name = format!("Tab {at}");
                M::RenameTab {
                    page,
                    view,
                    tab,
                    name,
                }
            })
        }),
        ("the same Tab changed at once", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let change = TabChange {
                    name: Some(format!("Tab {at}")),
                    layout: Some(one_of(at, [Layout::Board, Layout::Table])),
                    group: Some(one_of(at, [Some(status.clone()), None])),
                    ..TabChange::default()
                };
                M::SetTab {
                    page,
                    view,
                    tab,
                    change: Box::new(change),
                }
            })
        }),
        ("the same Tab laid out", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let layout = one_of(at, [Layout::Board, Layout::Table]);
                M::SetTabLayout {
                    page,
                    view,
                    tab,
                    layout,
                }
            })
        }),
        ("the same Tab grouped", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let group = one_of(at, [Some(status.clone()), None]);
                M::SetTabGroup {
                    page,
                    view,
                    tab,
                    group,
                }
            })
        }),
        ("the same Tab grouped twice", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let group = one_of(at, [Some(date.clone()), None]);
                M::SetTabSubGroup {
                    page,
                    view,
                    tab,
                    group,
                }
            })
        }),
        ("the same Tab by week", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let unit = one_of(at, [GroupUnit::Week, GroupUnit::Month]);
                M::SetTabGroupUnit {
                    page,
                    view,
                    tab,
                    unit,
                }
            })
        }),
        ("the same Tab showing a week", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let week = at.is_multiple_of(2);
                M::SetTabWeek {
                    page,
                    view,
                    tab,
                    week,
                }
            })
        }),
        ("the same Fields on cards", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let cards = one_of(at, [Some(vec![number.clone()]), None]);
                M::SetTabCards {
                    page,
                    view,
                    tab,
                    cards,
                }
            })
        }),
        ("the same day of a Tab", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let date = one_of(at, [Some(date.clone()), None]);
                M::SetTabDate {
                    page,
                    view,
                    tab,
                    date,
                }
            })
        }),
        ("the same Tab sorted", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let descending = at.is_multiple_of(2);
                let field = number.clone();
                let sorts = vec![Sort { field, descending }];
                M::SetTabSort {
                    page,
                    view,
                    tab,
                    sorts,
                }
            })
        }),
        ("the same Tab filtered", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let field = number.clone();
                let matches = Match::Above(Cell::Number(at as f64));
                let filters = vec![Filter { field, matches }];
                M::SetTabFilter {
                    page,
                    view,
                    tab,
                    filters,
                }
            })
        }),
        ("the same total of a Tab", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let total = one_of(at, [Some(Total::Sum), Some(Total::Max)]);
                let field = number.clone();
                M::SetTabTotal {
                    page,
                    view,
                    tab,
                    field,
                    total,
                }
            })
        }),
        ("the same group folded", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let folded = vec![chosen(at)];
                M::SetTabFolded {
                    page,
                    view,
                    tab,
                    folded,
                }
            })
        }),
        ("the same inner group folded", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let folded = vec![chosen(at)];
                M::SetTabSubFolded {
                    page,
                    view,
                    tab,
                    folded,
                }
            })
        }),
        ("the same limit of a group", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let (field, value) = (status.clone(), chosen(0));
                let rows = Some(at as u32 % 5 + 1);
                M::SetTabLimit {
                    page,
                    view,
                    tab,
                    field,
                    value,
                    rows,
                }
            })
        }),
        ("the same empty groups shown", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let (field, shown) = (status.clone(), at.is_multiple_of(2));
                M::SetTabEmptyGroups {
                    page,
                    view,
                    tab,
                    field,
                    shown,
                }
            })
        }),
        ("the same group hidden", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let (field, value) = (status.clone(), chosen(0));
                let hidden = at.is_multiple_of(2);
                M::SetTabHidden {
                    page,
                    view,
                    tab,
                    field,
                    value,
                    hidden,
                }
            })
        }),
        ("the same Table shown elsewhere", {
            Box::new(|at, _| M::SetViewTables {
                page: page.clone(),
                view: joined.clone(),
                tables: one_of(
                    at,
                    [
                        vec![projects.clone(), table.clone()],
                        vec![table.clone(), projects.clone()],
                    ],
                ),
            })
        }),
        ("the same column named", {
            Box::new(|at, _| M::NameColumn {
                page: page.clone(),
                view: joined.clone(),
                column: title.clone(),
                name: format!("Name {at}"),
            })
        }),
        ("the same column shown and not", {
            Box::new(|at, _| M::ShowColumn {
                page: page.clone(),
                view: joined.clone(),
                column: number.clone(),
                shown: !at.is_multiple_of(2),
            })
        }),
        ("the same values ordered", {
            Box::new(|at, _| M::OrderValues {
                page: page.clone(),
                view: joined.clone(),
                column: status.clone(),
                values: one_of(
                    at,
                    [
                        vec![options[1].clone(), options[0].clone()],
                        vec![options[0].clone(), options[1].clone()],
                    ],
                ),
            })
        }),
        ("the same Tab moved", {
            Box::new(|at, _| {
                let (page, view, tab) = on();
                let after = one_of(at, [Some(last.clone()), None]);
                M::MoveTab {
                    page,
                    view,
                    tab,
                    after,
                }
            })
        }),
        ("the same Field in a column and apart", {
            Box::new(|at, _| M::JoinField {
                page: page.clone(),
                view: joined.clone(),
                table: projects.clone(),
                field: theirs.clone(),
                column: one_of(at, [None, Some(status.clone())]),
            })
        }),
        ("the same option with another value", {
            Box::new(|at, _| M::JoinValue {
                page: page.clone(),
                view: joined.clone(),
                table: projects.clone(),
                option: their.clone(),
                value: Some(options[at % 2].clone()),
            })
        }),
        ("the same row moved in a View", {
            Box::new(|at, _| M::MoveViewRow {
                page: page.clone(),
                view: joined.clone(),
                block: table.clone(),
                row: rows[0].clone(),
                place: one_of(at, [Place::Last, Place::First]),
                group: None,
                from: None,
                sub: None,
            })
        }),
        ("the same View of another Table", {
            Box::new(|at, _| M::SetViewTable {
                page: page.clone(),
                view: view.clone(),
                table: one_of(at, [projects.clone(), table.clone()]),
            })
        }),
    ];
    repeated.all(w, turns);
}
