use crate::{
    KitError,
    database::{self, PoolSettings},
    migration::Migrations,
};
pub use flare_im_plugin_runtime::test_support::{ADMIN_URL, ScratchDatabase};
use sqlx::{PgPool, postgres::PgPoolOptions};

/// One disposable database: each schema migrated by the owner and granted to a runtime role of
/// its own, as in production. Every test gets its own database, so tests run in parallel.
/// Call `cleanup` at the end of the test; a test that fails leaves its database to the cluster.
pub struct TestDatabase {
    scratch: ScratchDatabase,
    /// The schema owner, with `search_path` set to the schemas in the order given.
    pub owner: PgPool,
    /// The runtime role of the first schema.
    pub runtime: PgPool,
    runtimes: Vec<(String, PgPool)>,
}

impl TestDatabase {
    /// Panics without [`ADMIN_URL`]: a PostgreSQL test run on purpose must not pass by doing nothing.
    pub async fn provision(schemas: &[&Migrations]) -> Result<Self, KitError> {
        assert!(!schemas.is_empty(), "provision at least one schema");
        let mut scratch = ScratchDatabase::create().await?;
        match Self::open(&mut scratch, schemas).await {
            Ok((owner, runtimes)) => Ok(Self {
                scratch,
                owner,
                runtime: runtimes[0].1.clone(),
                runtimes,
            }),
            Err(error) => {
                scratch.drop().await?;
                Err(error)
            }
        }
    }

    async fn open(
        scratch: &mut ScratchDatabase,
        schemas: &[&Migrations],
    ) -> Result<(PgPool, Vec<(String, PgPool)>), KitError> {
        let options = scratch.options.clone();
        let search_path: Vec<&str> = schemas.iter().map(|m| m.schema()).collect();
        let owner = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(
                options
                    .clone()
                    .options([("search_path", search_path.join(","))]),
            )
            .await?;
        let mut runtimes = Vec::new();
        for migrations in schemas {
            let (role, password) = scratch.create_role().await?;
            migrations.apply(&owner).await?;
            migrations.grant(&owner, &role).await?;
            let runtime_options = database::bind_options(
                options.clone().username(&role).password(&password),
                PoolSettings::new(migrations.schema()),
            )?;
            // Concurrency tests hold many connections at once.
            let runtime = PgPoolOptions::new()
                .max_connections(16)
                .connect_with(runtime_options)
                .await?;
            migrations.check(&runtime).await?;
            runtimes.push((migrations.schema().to_owned(), runtime));
        }
        Ok((owner, runtimes))
    }

    /// The runtime role of `schema`, one of the schemas provisioned.
    pub fn runtime_of(&self, schema: &str) -> &PgPool {
        self.runtimes
            .iter()
            .find(|(name, _)| name == schema)
            .map(|(_, pool)| pool)
            .unwrap_or_else(|| panic!("schema {schema} was not provisioned"))
    }

    pub async fn cleanup(self) -> Result<(), KitError> {
        for (_, runtime) in &self.runtimes {
            runtime.close().await;
        }
        self.owner.close().await;
        Ok(self.scratch.drop().await?)
    }
}
