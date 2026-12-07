use std::collections::BTreeMap;

use laravel::config::Env;
use laravel::db::Json;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel_rust_quebec_vendors::{
    QuebecVendorsServiceProvider, Vendor, VendorIssue, VendorRisk, VendorRole, VendorsConfig,
    report,
};

fn app() -> Application {
    Application::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", "sqlite::memory:"),
        ]))
        .with_providers(|providers| {
            providers.add(QuebecVendorsServiceProvider(VendorsConfig {
                checklist: vec![
                    ("mandate_only".into(), "Mandate only".into()),
                    ("outside_quebec_protection".into(), "Outside".into()),
                ],
                ..VendorsConfig::default()
            }));
        })
        .refresh_database()
        .create()
}

fn ticked(keys: &[&str]) -> Json<BTreeMap<String, bool>> {
    Json(
        keys.iter()
            .map(|key| ((*key).to_owned(), true))
            .collect::<BTreeMap<_, _>>(),
    )
}

#[test]
fn service_providers_need_the_s_18_3_contract() {
    let defaults = VendorsConfig::default();
    assert_eq!(defaults.checklist.len(), 6);
    assert_eq!(defaults.checklist[0].0, "confidentiality_measures");
    assert_eq!(defaults.home, vec!["QC"]);
    assert!(VendorRole::ServiceProvider.needs_agreement());
    assert!(!VendorRole::ThirdParty.needs_agreement());
}

#[tokio::test]
async fn issues_follow_the_vendor_lifecycle() {
    app()
        .scope(async || {
            let mut shipping = create!(Vendor {
                name: "ShipFast",
                role: VendorRole::ServiceProvider,
                risk: VendorRisk::High,
                dpa_signed_at: "2026-01-10".parse::<laravel::time::civil::Date>()?,
                dpa_checklist: ticked(&["mandate_only"]),
            })
            .await?;
            assert_eq!(shipping.location, "QC", "database default");
            assert!(!shipping.is_outside_quebec());
            assert!(
                shipping.missing_checklist_items().is_empty(),
                "outside_quebec_protection only counts outside Quebec"
            );
            assert!(shipping.issues().is_empty());

            let hosting = create!(Vendor {
                name: "CloudBox",
                role: VendorRole::ServiceProvider,
                location: "us",
                dpa_signed_at: "2026-01-10".parse::<laravel::time::civil::Date>()?,
                dpa_checklist: ticked(&["mandate_only"]),
            })
            .await?;
            assert!(hosting.is_outside_quebec());
            assert_eq!(
                hosting.missing_checklist_items(),
                vec!["outside_quebec_protection"]
            );
            assert_eq!(
                hosting.issues(),
                vec![
                    VendorIssue::AgreementIncomplete,
                    VendorIssue::AssessmentMissing
                ]
            );

            let mailer = create!(Vendor {
                name: "MailCo",
                role: VendorRole::ServiceProvider,
                location: "qc",
            })
            .await?;
            assert_eq!(mailer.issues(), vec![VendorIssue::AgreementMissing]);

            let ads = create!(Vendor {
                name: "AdNet",
                role: VendorRole::ThirdParty,
                location: "ON",
                pia_completed_at: "2026-02-01".parse::<laravel::time::civil::Date>()?,
                created_at: laravel::now().minus(4.years()),
            })
            .await?;
            assert_eq!(ads.risk, VendorRisk::Medium, "database default");
            assert_eq!(
                ads.issues(),
                vec![VendorIssue::ReviewDue],
                "third parties need no contract; the assessment is done"
            );
            assert_eq!(report(true).await?.len(), 3);

            shipping.terminate().await?;
            assert_eq!(shipping.issues(), vec![VendorIssue::DataReturnPending]);
            shipping.confirm_data_returned().await?;
            assert!(shipping.issues().is_empty());
            assert_eq!(
                Vendor::active()
                    .await?
                    .iter()
                    .map(|v| v.name.as_str())
                    .collect::<Vec<_>>(),
                vec!["AdNet", "CloudBox", "MailCo"]
            );
            let rows = report(false).await?;
            assert_eq!(rows[1].location, "us");
            assert!(
                rows[3].next_review.is_none(),
                "terminated vendors are not reviewed"
            );
            Ok::<(), laravel::Error>(())
        })
        .await
        .unwrap();
}
