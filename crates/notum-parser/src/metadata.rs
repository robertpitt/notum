//! Keep submission data out of the visible title and author text.
use super::{Args, Author, Publication, Result, quoted};

impl Args<'_> {
    fn metadata(&mut self, command: &str, key: &str) -> Result<Option<String>> {
        let Some(raw) = self.options.remove(key) else {
            return Ok(None);
        };
        notum_schema::command(command)
            .and_then(|spec| spec.option(key))
            .ok_or_else(|| format!("unknown @{command} option {key}"))?
            .validate(raw)?;
        Ok(Some(quoted(raw)?.trim().to_owned()))
    }

    pub(super) fn author(&mut self) -> Result<Option<Box<Author>>> {
        let author = Author {
            affiliation: self.metadata("author", "affiliation")?,
            department: self.metadata("author", "department")?,
            city: self.metadata("author", "city")?,
            country: self.metadata("author", "country")?,
            email: self.metadata("author", "email")?,
            orcid: self.metadata("author", "orcid")?,
            corresponding: self.switch("corresponding", "on")?,
        };
        Ok((author != Author::default()).then(|| Box::new(author)))
    }

    pub(super) fn publication(&mut self) -> Result<Publication> {
        Ok(Publication {
            short_title: self.metadata("title", "short_title")?,
            keywords: self.metadata("title", "keywords")?,
            conference: self.metadata("title", "conference")?,
            date: self.metadata("title", "date")?,
            location: self.metadata("title", "location")?,
            doi: self.metadata("title", "doi")?,
            isbn: self.metadata("title", "isbn")?,
        })
    }
}
