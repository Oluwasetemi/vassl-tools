//! Global search over the records already loaded for the signed-in user.

use crate::{Product, Project, Quotation, Supplier};

/// The most hits one search returns.
pub const MAX_SEARCH_HITS: usize = 50;

/// What a search hit points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTarget {
    Product(i64),
    Supplier(i64),
    Project(i64),
    Quotation(i64),
}

impl SearchTarget {
    #[must_use]
    pub fn kind_label(self) -> &'static str {
        match self {
            Self::Product(_) => "Product",
            Self::Supplier(_) => "Supplier",
            Self::Project(_) => "Project",
            Self::Quotation(_) => "Quotation",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub target: SearchTarget,
    /// The record's name.
    pub label: String,
    /// A second line that tells similar records apart, such as a SKU or client.
    pub detail: String,
}

/// The records a search looks through. Leave a slice empty to keep its kind out of the results,
/// for example when the user may not open that section.
#[derive(Debug, Clone, Copy, Default)]
pub struct SearchSources<'a> {
    pub products: &'a [Product],
    pub suppliers: &'a [Supplier],
    pub projects: &'a [Project],
    pub quotations: &'a [Quotation],
}

/// How well a hit matched; lower sorts first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Exact,
    Prefix,
    Contains,
}

fn rank(query: &str, fields: &[&str]) -> Option<Rank> {
    fields
        .iter()
        .filter_map(|field| {
            let field = field.to_lowercase();
            if field == query {
                Some(Rank::Exact)
            } else if field.starts_with(query) {
                Some(Rank::Prefix)
            } else if field.contains(query) {
                Some(Rank::Contains)
            } else {
                None
            }
        })
        .min()
}

/// Finds records whose names, codes or contacts contain `query`, ignoring case.
///
/// Exact and prefix matches come first; within a rank, products come before suppliers, projects
/// and quotations, each in the order given. A blank query finds nothing.
#[must_use]
pub fn search(query: &str, sources: SearchSources<'_>) -> Vec<SearchHit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }

    // Rank first and build the display strings only for records that match.
    let mut hits: Vec<(Rank, SearchHit)> = Vec::new();
    let mut push = |fields: &[&str], hit: &dyn Fn() -> SearchHit| {
        if let Some(rank) = rank(&query, fields) {
            hits.push((rank, hit()));
        }
    };

    for product in sources.products {
        push(
            &[
                &product.name,
                &product.sku,
                product.model_number.as_deref().unwrap_or_default(),
                product.part_number.as_deref().unwrap_or_default(),
            ],
            &|| SearchHit {
                target: SearchTarget::Product(product.id),
                label: product.name.clone(),
                detail: product.sku.clone(),
            },
        );
    }
    for supplier in sources.suppliers {
        push(
            &[
                &supplier.name,
                supplier.email.as_deref().unwrap_or_default(),
                supplier.contact_person.as_deref().unwrap_or_default(),
            ],
            &|| SearchHit {
                target: SearchTarget::Supplier(supplier.id),
                label: supplier.name.clone(),
                detail: supplier
                    .email
                    .clone()
                    .or_else(|| supplier.contact_person.clone())
                    .unwrap_or_default(),
            },
        );
    }
    for project in sources.projects {
        push(&[&project.name, &project.client_name], &|| SearchHit {
            target: SearchTarget::Project(project.id),
            label: project.name.clone(),
            detail: project.client_name.clone(),
        });
    }
    // Each quotation looks up its project; index them once instead of scanning per quotation.
    let projects_by_id: std::collections::HashMap<i64, &Project> = if sources.quotations.is_empty()
    {
        std::collections::HashMap::new()
    } else {
        sources.projects.iter().map(|p| (p.id, p)).collect()
    };
    for quotation in sources.quotations {
        let project = projects_by_id.get(&quotation.project_id).copied();
        let client = project.map_or("", |project| project.client_name.as_str());
        push(&[&quotation.reference_number, client], &|| SearchHit {
            target: SearchTarget::Quotation(quotation.id),
            label: quotation.reference_number.clone(),
            detail: project.map_or_else(String::new, |project| {
                format!("{} · {}", project.name, project.client_name)
            }),
        });
    }

    // A stable sort keeps the kind and source order within each rank.
    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter()
        .map(|(_, hit)| hit)
        .take(MAX_SEARCH_HITS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProjectStatus, QuotationStatus};

    fn product(id: i64, sku: &str, name: &str) -> Product {
        Product {
            id,
            sku: sku.into(),
            name: name.into(),
            category: None,
            unit: "pcs".into(),
            min_stock_level: 0.0,
            description: None,
            notes: None,
            preferred_supplier_id: None,
            created_at: String::new(),
            model_number: None,
            part_number: None,
            duty_percent: 0.0,
            end_of_life: false,
            replacement: None,
        }
    }

    fn supplier(id: i64, name: &str, email: Option<&str>) -> Supplier {
        Supplier {
            id,
            name: name.into(),
            contact_person: None,
            email: email.map(Into::into),
            phone: None,
            address: None,
            notes: None,
            created_at: String::new(),
        }
    }

    fn project(id: i64, name: &str, client: &str) -> Project {
        Project {
            id,
            name: name.into(),
            client_name: client.into(),
            client_address: None,
            client_attn: None,
            client_tel: None,
            description: None,
            status: ProjectStatus::Active,
            created_at: String::new(),
            date_started: None,
            date_completed: None,
            technicians: None,
            client_contact: None,
            vassl_contact: None,
            signedoff_date: None,
        }
    }

    fn quotation(id: i64, project_id: i64, reference: &str) -> Quotation {
        Quotation {
            id,
            project_id,
            reference_number: reference.into(),
            status: QuotationStatus::Draft,
            notes: None,
            quotation_date: None,
            exchange_rate_jmd: 155.0,
            discount_percent: 0.0,
            gct_percent: 15.0,
            validity_days: 30,
            created_by: "admin".into(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn targets(hits: &[SearchHit]) -> Vec<SearchTarget> {
        hits.iter().map(|hit| hit.target).collect()
    }

    #[test]
    fn blank_query_finds_nothing() {
        let products = [product(1, "CAM-001", "Camera")];
        let sources = SearchSources {
            products: &products,
            ..SearchSources::default()
        };
        assert!(search("   ", sources).is_empty());
    }

    #[test]
    fn matches_products_by_name_or_sku_ignoring_case() {
        let products = [
            product(1, "CAM-001", "IP Camera"),
            product(2, "NVR-001", "Recorder"),
        ];
        let sources = SearchSources {
            products: &products,
            ..SearchSources::default()
        };
        assert_eq!(
            targets(&search("camera", sources)),
            [SearchTarget::Product(1)]
        );
        assert_eq!(
            targets(&search("nvr-", sources)),
            [SearchTarget::Product(2)]
        );
    }

    #[test]
    fn matches_suppliers_by_email_and_projects_by_client() {
        let suppliers = [supplier(3, "Acme Ltd", Some("sales@acme.test"))];
        let projects = [project(4, "CCTV install", "Sony Corp")];
        let sources = SearchSources {
            suppliers: &suppliers,
            projects: &projects,
            ..SearchSources::default()
        };
        assert_eq!(
            targets(&search("sales@", sources)),
            [SearchTarget::Supplier(3)]
        );
        assert_eq!(
            targets(&search("sony", sources)),
            [SearchTarget::Project(4)]
        );
    }

    #[test]
    fn matches_quotations_by_reference_or_client() {
        let projects = [project(4, "CCTV install", "Sony Corp")];
        let quotations = [quotation(9, 4, "Q-2026-0007")];
        let sources = SearchSources {
            projects: &projects,
            quotations: &quotations,
            ..SearchSources::default()
        };
        let hits = search("q-2026", sources);
        assert_eq!(targets(&hits), [SearchTarget::Quotation(9)]);
        assert_eq!(hits[0].detail, "CCTV install · Sony Corp");
        assert_eq!(
            targets(&search("sony", sources)),
            [SearchTarget::Project(4), SearchTarget::Quotation(9)]
        );
    }

    #[test]
    fn exact_and_prefix_matches_come_first() {
        let products = [
            product(1, "X-1", "Outdoor camera"),
            product(2, "X-2", "Camera mount"),
            product(3, "X-3", "Camera"),
        ];
        let sources = SearchSources {
            products: &products,
            ..SearchSources::default()
        };
        assert_eq!(
            targets(&search("camera", sources)),
            [
                SearchTarget::Product(3),
                SearchTarget::Product(2),
                SearchTarget::Product(1)
            ]
        );
    }

    #[test]
    fn results_are_capped() {
        let products: Vec<_> = (0..60).map(|id| product(id, "SKU", "Camera")).collect();
        let sources = SearchSources {
            products: &products,
            ..SearchSources::default()
        };
        assert_eq!(search("camera", sources).len(), MAX_SEARCH_HITS);
    }
}
