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
}

impl NewProject {
    /// Trims every field, turns blank optional fields into `None` and checks required ones.
    ///
    /// # Errors
    ///
    /// Fails when the project name or client name is blank.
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
}
