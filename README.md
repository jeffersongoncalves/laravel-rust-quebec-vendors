![Laravel Rust Quebec Vendors](banners/laravel-rust-quebec-vendors.png)

# Laravel Rust Quebec Vendors

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-quebec-vendors?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-quebec-vendors/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-quebec-vendors/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-quebec-vendors/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-quebec-vendors?style=flat-square)](LICENSE.md)

A register of the service providers and third parties you communicate personal information to, under Quebec's private sector act as amended by Law 25, for [Laravel for Rust](https://laravel.com/rust).

Rust port of [jeffersongoncalves/laravel-quebec-vendors](https://github.com/jeffersongoncalves/laravel-quebec-vendors).

A business that communicates personal information to a service provider needs a written mandate or contract that covers the measures of s. 18.3, and must assess privacy factors before communicating it outside Quebec (s. 17). For each vendor you record:

- its **role**: service provider (needs the contract) or third party;
- its **location** (province or country) and, outside Quebec, the **privacy impact assessment**;
- a **risk tier**, which sets how often the vendor must be reviewed;
- the **contract**: when it was signed and when it expires, plus the s. 18.3 checklist;
- when the relationship **ended**, and whether the information was destroyed or returned.

Each vendor then tells you what it still owes.

> This package gives you tooling. It does not make you compliant on its own. Your contracts need legal review.

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
laravel-rust-quebec-vendors = { git = "https://github.com/jeffersongoncalves/laravel-rust-quebec-vendors" }
```

```rust
use laravel_rust_quebec_vendors::QuebecVendorsServiceProvider;

.with_providers(|providers| {
    providers.add(QuebecVendorsServiceProvider::default());
})
```

The provider registers the `quebec_vendors` migration and the `quebec:vendors` command.

## Configuration

The checklist, the review intervals and the home locations live in `VendorsConfig`:

```rust
use laravel_rust_quebec_vendors::{QuebecVendorsServiceProvider, VendorsConfig};

providers.add(QuebecVendorsServiceProvider(VendorsConfig {
    home: vec!["QC".into()],
    ..VendorsConfig::default()
}));
```

Default checklist (s. 18.3): confidentiality measures, use only for the mandate, no retention after the contract, notice of any confidentiality incident to your person in charge, your right to verify, and, outside Quebec only, adequate protection as the assessment requires (s. 17).

Reviews are due every 12 months for high risk, 24 for medium and 36 for low. Any location not in `home` (`["QC"]`, case-insensitive) counts as outside Quebec, including another province.

## Usage

```rust
use std::collections::BTreeMap;
use laravel::db::Json;
use laravel::model::create;
use laravel_rust_quebec_vendors::{Vendor, VendorRisk, VendorRole};

let mut hosting = create!(Vendor {
    name: "CloudBox",
    role: VendorRole::ServiceProvider,
    location: "US",
    data_categories: Json(vec!["name".to_owned(), "email".to_owned()]),
    risk: VendorRisk::High,
    dpa_signed_at: "2026-01-10".parse::<laravel::time::civil::Date>()?,
    dpa_checklist: Json(BTreeMap::from([("mandate_only".to_owned(), true)])),
})
.await?;

hosting.issues();                  // [AgreementIncomplete, AssessmentMissing]
hosting.missing_checklist_items(); // ["confidentiality_measures", ..., "outside_quebec_protection"]
hosting.is_outside_quebec();       // true
hosting.next_review_at();          // reviewed_at (or created_at) + interval for its risk
hosting.mark_reviewed().await?;

hosting.terminate().await?;        // contract ended
hosting.confirm_data_returned().await?;

Vendor::active().await?;           // not terminated, by name
```

### Issues

| Issue | When |
|---|---|
| `agreement_missing` | a service provider has no written contract (third parties are not flagged) |
| `agreement_expired` | `dpa_expires_at` has passed |
| `agreement_incomplete` | the contract misses a checklist item |
| `assessment_missing` | the vendor is outside Quebec and `pia_completed_at` is empty |
| `review_due` | the last review is older than the interval for its risk tier |
| `data_return_pending` | the vendor was terminated and the destruction or return is not confirmed |

After `terminate()`, only `data_return_pending` applies. `VendorIssue::description()` gives the text.

## Report

```bash
cargo run -- quebec:vendors             # every vendor, its location, next review and issues
cargo run -- quebec:vendors --issues    # only those with issues
cargo run -- quebec:vendors --json
```

`report(only_issues)` returns the same rows in code.

Differences from the PHP package: the table name is fixed (`quebec_vendors`), the default location is the column default (`QC`), and the checklist, review intervals and home locations are set in code instead of a config file.

## Testing

```bash
cargo test
```

On Windows, run the database tests in Docker (`rust:1`); SQLite paths on `D:\` trip the test database.

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
