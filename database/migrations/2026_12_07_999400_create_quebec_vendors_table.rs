use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("quebec_vendors", |table| {
            table.id();
            table.string("name");
            // NEQ or foreign registration.
            table.string("document").nullable();
            table.string("role");
            table.text("services").nullable();
            table.json("data_categories").nullable();
            // Province (QC, ON...) or ISO 3166-1 alpha-2 country where the information is held.
            table.string("location").default("QC");
            table.date("pia_completed_at").nullable();
            table.string("pia_reference").nullable();
            table.string("risk").default("medium");
            table.date("dpa_signed_at").nullable();
            table.date("dpa_expires_at").nullable();
            table.json("dpa_checklist").nullable();
            table.string("contact").nullable();
            table.timestamp("reviewed_at").nullable();
            table.timestamp("terminated_at").nullable();
            table.timestamp("data_returned_at").nullable();
            table.text("notes").nullable();
            table.timestamps();
        })
        .await?;
    Ok(())
}
