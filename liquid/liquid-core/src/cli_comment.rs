use liquid_channel::{COMMENTS_DEFAULT, COMMENTS_MAX, Failure};
use serde_json::{Value, json};

use crate::cli::{Answer, Call, answer, missing, usage};
use crate::role::Scope;
use crate::store::Store;
use crate::{Comment, CommentId, Created, Mutation, PageId, Workspace};

fn shown(comment: &Comment) -> Value {
    let mut shown = json!({
        "id": comment.id.to_string(),
        "author": crate::actor_label(&comment.author),
        "agent": crate::by_agent(&comment.author),
        "at": comment.at,
        "text": comment.text,
        "resolved": comment.resolved,
    });
    if let Some(quote) = &comment.quote {
        shown["quote"] = json!(quote.masked());
    }
    if let Some(top) = &comment.answers {
        shown["answers"] = json!(top.to_string());
    }
    if comment.edited {
        shown["edited"] = json!(true);
    }
    shown
}

impl<S: Store> Workspace<S> {
    fn commented_page(&mut self, call: &Call) -> Result<PageId, Failure> {
        match (call.text("page")?, call.text("row")?) {
            (Some(page), None) => self.any_page_id(call, page),
            (None, Some(row)) => self.page_of_row(call, row)?.ok_or_else(|| missing("row")),
            _ => Err(usage("Name one of --page and --row.")),
        }
    }

    fn comment_named(&mut self, call: &Call) -> Result<(PageId, CommentId), Failure> {
        let given = call.required("comment")?;
        let found = CommentId::parse(given)
            .map(|comment| Ok::<_, Failure>((self.page_of_comment(&comment)?, comment)))
            .transpose()?;
        if let Some((Some(page), comment)) = found
            && self.may_read(call, &Scope::Page(page.clone()))?
        {
            return Ok((page, comment));
        }
        Err(missing("comment"))
    }

    pub(crate) fn comments_listed(&mut self, call: &Call) -> Answer {
        let page = self.commented_page(call)?;
        let holds = format!("A page holds at most {COMMENTS_MAX} comments.");
        let window = call.window("comment list", holds, COMMENTS_MAX, COMMENTS_DEFAULT)?;
        let mut comments = self.comments(&page)?;
        if call.is_set("open")? {
            comments.retain(|comment| !comment.resolved);
        }
        let listed: Vec<Value> = comments
            .iter()
            .skip(window.start)
            .take(window.limit)
            .map(shown)
            .collect();
        let next = window.start + listed.len();
        Ok(json!({
            "page": page.to_string(),
            "comments": listed,
            "count": comments.len(),
            "cursor": (next < comments.len()).then(|| next.to_string()),
        }))
    }

    pub(crate) fn comment_added(&mut self, call: &mut Call) -> Answer {
        let page = self.commented_page(call)?;
        self.comment_written(call, page, None)
    }

    pub(crate) fn comment_answered(&mut self, call: &mut Call) -> Answer {
        let (page, comment) = self.comment_named(call)?;
        self.comment_written(call, page, Some(comment))
    }

    fn comment_written(
        &mut self,
        call: &mut Call,
        page: PageId,
        answers: Option<CommentId>,
    ) -> Answer {
        let add = Mutation::AddComment {
            page,
            text: call.required("text")?.to_owned(),
            answers,
            id: None,
        };
        let applied = self.write_as(call, add)?;
        let mut made = answer(&applied);
        if let Some(Created::Comment(comment)) = applied.created {
            made["comment"] = json!(comment.to_string());
        }
        Ok(made)
    }

    pub(crate) fn comment_resolved(&mut self, call: &mut Call) -> Answer {
        let (page, comment) = self.comment_named(call)?;
        let resolve = Mutation::ResolveComment {
            page,
            comment,
            resolved: true,
        };
        Ok(answer(&self.write_as(call, resolve)?))
    }
}
