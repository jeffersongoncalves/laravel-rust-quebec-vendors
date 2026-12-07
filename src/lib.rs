//! Vendor register under Quebec Law 25 for Laravel for Rust: the service providers and third
//! parties you communicate personal information to, the written contract terms of s. 18.3, the
//! privacy impact assessment before communicating outside Quebec (s. 17), periodic reviews and
//! offboarding. Each [`Vendor`] tells you what it still owes with [`Vendor::issues`].

use std::collections::BTreeMap;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db::Json;
use laravel::foundation::ServiceProvider;
use laravel::model::{model, update};
use laravel::prelude::*;
use laravel::time::{Dates, Timestamp, ToSpan, civil::Date};
use serde::{Deserialize, Serialize};

/// Package config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorsConfig {
    /// What the written contract with a service provider must cover (s. 18.3): `(key, term)`.
    /// `outside_quebec_protection` only applies to vendors outside Quebec.
    pub checklist: Vec<(String, String)>,
    /// Months between reviews, per risk tier.
    pub review_months: BTreeMap<VendorRisk, i64>,
    /// Locations that count as Quebec (no assessment needed). Anything else is outside Quebec.
    pub home: Vec<String>,
}

/// The checklist item that only applies outside Quebec.
pub const OUTSIDE_QUEBEC_ITEM: &str = "outside_quebec_protection";

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(key, text)| ((*key).to_owned(), (*text).to_owned()))
        .collect()
}

impl Default for VendorsConfig {
    fn default() -> Self {
        Self {
            checklist: pairs(&[
                (
                    "confidentiality_measures",
                    "Measures the provider must take to protect the confidentiality of the information (s. 18.3)",
                ),
                (
                    "mandate_only",
                    "The information is used only to carry out the mandate or the contract (s. 18.3)",
                ),
                (
                    "no_retention",
                    "The information is not kept after the contract ends (s. 18.3)",
                ),
                (
                    "incident_notice",
                    "The provider notifies your person in charge without delay of any breach, or attempted breach, of confidentiality (s. 18.3)",
                ),
                (
                    "verification",
                    "You may conduct any verification relating to confidentiality (s. 18.3)",
                ),
                (
                    OUTSIDE_QUEBEC_ITEM,
                    "Outside Quebec: the information receives adequate protection, as the privacy impact assessment requires (s. 17)",
                ),
            ]),
            review_months: BTreeMap::from([
                (VendorRisk::Low, 36),
                (VendorRisk::Medium, 24),
                (VendorRisk::High, 12),
            ]),
            home: vec!["QC".to_owned()],
        }
    }
}

fn settings() -> VendorsConfig {
    laravel::config::config().section::<VendorsConfig>().clone()
}

/// Who receives the personal information.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum VendorRole {
    /// Receives the information to carry out a mandate or a service contract (s. 18.3).
    ServiceProvider,
    /// Anyone else you communicate the information to.
    ThirdParty,
}

impl VendorRole {
    /// Whether s. 18.3 requires a written mandate or contract with this role.
    #[must_use]
    pub const fn needs_agreement(self) -> bool {
        matches!(self, Self::ServiceProvider)
    }
}

/// Sets how often the vendor is reviewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum VendorRisk {
    Low,
    Medium,
    High,
}

/// A gap to fix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VendorIssue {
    AgreementMissing,
    AgreementExpired,
    AgreementIncomplete,
    AssessmentMissing,
    ReviewDue,
    DataReturnPending,
}

impl VendorIssue {
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::AgreementMissing => "No written mandate or service contract (s. 18.3)",
            Self::AgreementExpired => "The contract has expired",
            Self::AgreementIncomplete => "The contract misses checklist items (s. 18.3)",
            Self::AssessmentMissing => "Outside Quebec without a privacy impact assessment (s. 17)",
            Self::ReviewDue => "Periodic review is due",
            Self::DataReturnPending => {
                "Relationship ended, destruction or return of the information not confirmed"
            }
        }
    }
}

/// Someone you communicate personal information to: a service provider (s. 18.3) or a third party.
#[model(table = "quebec_vendors")]
pub struct Vendor {
    pub id: i64,
    pub name: String,
    /// NEQ or foreign registration.
    pub document: Option<String>,
    pub role: VendorRole,
    pub services: Option<String>,
    pub data_categories: Option<Json<Vec<String>>>,
    /// Province (QC, ON...) or ISO 3166-1 alpha-2 country where the information is held.
    #[default]
    pub location: String,
    /// Privacy impact assessment before communicating outside Quebec (s. 17).
    pub pia_completed_at: Option<Date>,
    pub pia_reference: Option<String>,
    #[default]
    pub risk: VendorRisk,
    pub dpa_signed_at: Option<Date>,
    pub dpa_expires_at: Option<Date>,
    /// Checklist key => ticked.
    pub dpa_checklist: Option<Json<BTreeMap<String, bool>>>,
    pub contact: Option<String>,
    pub reviewed_at: Option<Timestamp>,
    pub terminated_at: Option<Timestamp>,
    pub data_returned_at: Option<Timestamp>,
    pub notes: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Vendor {
    /// Gaps to fix. An ended relationship only owes the confirmation that the data was deleted
    /// or returned.
    #[must_use]
    pub fn issues(&self) -> Vec<VendorIssue> {
        if self.terminated_at.is_some() {
            return if self.data_returned_at.is_none() {
                vec![VendorIssue::DataReturnPending]
            } else {
                vec![]
            };
        }
        let mut issues = vec![];
        if self.role.needs_agreement() {
            match (self.dpa_signed_at, self.dpa_expires_at) {
                (None, _) => issues.push(VendorIssue::AgreementMissing),
                (Some(_), Some(expires)) if expires < laravel::time::today() => {
                    issues.push(VendorIssue::AgreementExpired);
                }
                _ => {}
            }
            if self.dpa_signed_at.is_some() && !self.missing_checklist_items().is_empty() {
                issues.push(VendorIssue::AgreementIncomplete);
            }
        }
        if self.is_outside_quebec() && self.pia_completed_at.is_none() {
            issues.push(VendorIssue::AssessmentMissing);
        }
        if self.next_review_at().is_past() {
            issues.push(VendorIssue::ReviewDue);
        }
        issues
    }

    /// Checklist keys not ticked yet. `outside_quebec_protection` only counts outside Quebec.
    #[must_use]
    pub fn missing_checklist_items(&self) -> Vec<String> {
        let ticked = self.dpa_checklist.as_ref().map(|json| &json.0);
        let outside = self.is_outside_quebec();
        settings()
            .checklist
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| outside || key != OUTSIDE_QUEBEC_ITEM)
            .filter(|key| ticked.and_then(|map| map.get(key)) != Some(&true))
            .collect()
    }

    /// Whether the location is not one of the configured `home` locations (case-insensitive).
    #[must_use]
    pub fn is_outside_quebec(&self) -> bool {
        !settings()
            .home
            .iter()
            .any(|home| home.eq_ignore_ascii_case(&self.location))
    }

    /// Last review (or creation) plus the risk tier's interval.
    #[must_use]
    pub fn next_review_at(&self) -> Timestamp {
        let months = settings()
            .review_months
            .get(&self.risk)
            .copied()
            .unwrap_or(12);
        self.reviewed_at
            .unwrap_or(self.created_at)
            .plus(months.months())
    }

    /// Active (not terminated) vendors, by name.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn active() -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::terminated_at.is_null())
            .order_by(Self::name.asc())
            .get()
            .await
    }

    /// # Errors
    ///
    /// When the update fails.
    pub async fn mark_reviewed(&mut self) -> laravel::Result<()> {
        let this = self;
        update!(this {
            reviewed_at: laravel::now()
        })
        .await?;
        Ok(())
    }

    /// The contract ended.
    ///
    /// # Errors
    ///
    /// When the update fails.
    pub async fn terminate(&mut self) -> laravel::Result<()> {
        let this = self;
        update!(this {
            terminated_at: laravel::now()
        })
        .await?;
        Ok(())
    }

    /// # Errors
    ///
    /// When the update fails.
    pub async fn confirm_data_returned(&mut self) -> laravel::Result<()> {
        let this = self;
        update!(this {
            data_returned_at: laravel::now()
        })
        .await?;
        Ok(())
    }
}

/// One row of the `quebec:vendors` report.
#[derive(Debug, Clone, Serialize)]
pub struct ReportRow {
    pub id: i64,
    pub name: String,
    pub role: VendorRole,
    pub location: String,
    pub risk: VendorRisk,
    pub next_review: Option<String>,
    pub issues: Vec<VendorIssue>,
}

/// Every vendor (or only those with issues), by name.
///
/// # Errors
///
/// When the query fails.
pub async fn report(only_issues: bool) -> laravel::Result<Vec<ReportRow>> {
    let vendors = Vendor::query().order_by(Vendor::name.asc()).get().await?;
    Ok(vendors
        .into_iter()
        .map(|vendor| ReportRow {
            next_review: vendor
                .terminated_at
                .is_none()
                .then(|| vendor.next_review_at().strftime("%Y-%m-%d").to_string()),
            issues: vendor.issues(),
            id: vendor.id,
            name: vendor.name,
            role: vendor.role,
            location: vendor.location,
            risk: vendor.risk,
        })
        .filter(|row| !only_issues || !row.issues.is_empty())
        .collect())
}

/// Registers the migration and `quebec:vendors`. Pass a [`VendorsConfig`] to change the checklist,
/// review intervals or home locations.
#[derive(Default)]
pub struct QuebecVendorsServiceProvider(pub VendorsConfig);

impl ServiceProvider for QuebecVendorsServiceProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        config.set(self.0.clone());
    }

    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.commands().add::<VendorsCommand>();
    }
}

/// `quebec:vendors [--json] [--issues]`.
#[derive(clap::Parser)]
#[command(
    name = "quebec:vendors",
    about = "List the vendors you communicate personal information to and what each one still owes"
)]
pub struct VendorsCommand {
    /// Output as JSON.
    #[arg(long)]
    json: bool,
    /// Only vendors with issues.
    #[arg(long)]
    issues: bool,
}

#[laravel::console::command]
impl VendorsCommand {
    async fn handle(self) -> laravel::Result<()> {
        let rows = report(self.issues).await?;
        if self.json {
            println!("{}", serde_json::to_string_pretty(&rows)?);
            return Ok(());
        }
        if rows.is_empty() {
            println!("No vendors to show.");
            return Ok(());
        }
        let mut with_issues = 0;
        for row in &rows {
            println!(
                "#{} {} ({:?}, {}, {:?} risk) next review: {}",
                row.id,
                row.name,
                row.role,
                row.location,
                row.risk,
                row.next_review.as_deref().unwrap_or("-"),
            );
            for issue in &row.issues {
                println!("    - {}", issue.description());
            }
            with_issues += usize::from(!row.issues.is_empty());
        }
        if with_issues > 0 {
            println!("{with_issues} vendor(s) with issues.");
        }
        Ok(())
    }
}

laravel::db::migrations!(fn migrations = "database/migrations");
