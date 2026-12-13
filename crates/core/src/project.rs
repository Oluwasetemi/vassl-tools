use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub client_name: String,
    pub client_address: Option<String>,
    pub client_attn: Option<String>,
    pub client_tel: Option<String>,
    pub description: Option<String>,
    pub status: ProjectStatus,
    pub created_at: String,
    pub date_started: Option<String>,
    pub date_completed: Option<String>,
    pub technicians: Option<String>,
    pub client_contact: Option<String>,
    pub vassl_contact: Option<String>,
    pub signedoff_date: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    #[default]
    Active,
    Completed,
    Archived,
}

impl ProjectStatus {
    pub const ALL: [Self; 3] = [Self::Active, Self::Completed, Self::Archived];

    /// The value stored in the database.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Archived => "archived",
        }
    }

    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.slug() == slug)
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Completed => "Completed",
            Self::Archived => "Archived",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewProject {
    pub name: String,
    pub client_name: String,
    pub client_address: Option<String>,
    pub client_attn: Option<String>,
    pub client_tel: Option<String>,
    pub description: Option<String>,
    pub status: ProjectStatus,
    pub date_started: Option<String>,
    pub date_completed: Option<String>,
    pub technicians: Option<String>,
    pub client_contact: Option<String>,
    pub vassl_contact: Option<String>,
    pub signedoff_date: Option<String>,
}

/// Why a project was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectError {
    #[error("Enter a project name.")]
    MissingName,
    #[error("Enter the client's name.")]
    MissingClient,
    #[error("{0} must look like 2026-12-31.")]
    InvalidDate(&'static str),
}

impl NewProject {
    /// Trims every field, turns blank optional fields into `None` and checks required and date
    /// fields.
    ///
    /// # Errors
    ///
    /// Fails when the project name or client name is blank, or a date is not `YYYY-MM-DD`.
    pub fn normalized(mut self) -> Result<Self, ProjectError> {
        self.name = self.name.trim().to_owned();
        self.client_name = self.client_name.trim().to_owned();
        if self.name.is_empty() {
            return Err(ProjectError::MissingName);
        }
        if self.client_name.is_empty() {
            return Err(ProjectError::MissingClient);
        }
        for field in [
            &mut self.client_address,
            &mut self.client_attn,
            &mut self.client_tel,
            &mut self.description,
            &mut self.date_started,
            &mut self.date_completed,
            &mut self.technicians,
            &mut self.client_contact,
            &mut self.vassl_contact,
            &mut self.signedoff_date,
        ] {
            *field = field
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
        }
        for (label, value) in [
            ("Start date", self.date_started.as_deref()),
            ("Completion date", self.date_completed.as_deref()),
            ("Sign-off date", self.signedoff_date.as_deref()),
        ] {
            if let Some(date) = value {
                if !crate::is_iso_date(date) {
                    return Err(ProjectError::InvalidDate(label));
                }
            }
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_requires_name_and_client_and_blanks_empty_fields() {
        let project = NewProject {
            name: " Head office CCTV ".into(),
            client_name: "Acme".into(),
            client_tel: Some("   ".into()),
            ..Default::default()
        }
        .normalized()
        .unwrap();
        assert_eq!(project.name, "Head office CCTV");
        assert_eq!(project.client_tel, None);

        let missing = NewProject {
            client_name: "Acme".into(),
            ..Default::default()
        };
        assert_eq!(missing.normalized().unwrap_err(), ProjectError::MissingName);
        let no_client = NewProject {
            name: "X".into(),
            ..Default::default()
        };
        assert_eq!(
            no_client.normalized().unwrap_err(),
            ProjectError::MissingClient
        );
    }

    #[test]
    fn status_slugs_round_trip() {
        for status in ProjectStatus::ALL {
            assert_eq!(ProjectStatus::from_slug(status.slug()), Some(status));
        }
    }

    #[test]
    fn normalized_checks_optional_dates_when_present() {
        let valid = NewProject {
            name: "Head office CCTV".into(),
            client_name: "Acme".into(),
            date_started: Some(" 2024-02-29 ".into()),
            date_completed: Some("   ".into()),
            signedoff_date: Some("2026-12-31".into()),
            ..Default::default()
        }
        .normalized()
        .unwrap();
        assert_eq!(valid.date_started.as_deref(), Some("2024-02-29"));
        assert_eq!(valid.date_completed, None);
        assert_eq!(valid.signedoff_date.as_deref(), Some("2026-12-31"));

        let bad_start = NewProject {
            name: "Site".into(),
            client_name: "Acme".into(),
            date_started: Some("2026-1-5".into()),
            ..Default::default()
        };
        assert_eq!(
            bad_start.normalized().unwrap_err(),
            ProjectError::InvalidDate("Start date")
        );

        let impossible_completed = NewProject {
            name: "Site".into(),
            client_name: "Acme".into(),
            date_completed: Some("2026-02-29".into()),
            ..Default::default()
        };
        assert_eq!(
            impossible_completed.normalized().unwrap_err(),
            ProjectError::InvalidDate("Completion date")
        );

        let bad_signoff = NewProject {
            name: "Site".into(),
            client_name: "Acme".into(),
            signedoff_date: Some("soon".into()),
            ..Default::default()
        };
        assert_eq!(
            bad_signoff.normalized().unwrap_err(),
            ProjectError::InvalidDate("Sign-off date")
        );
    }
}
