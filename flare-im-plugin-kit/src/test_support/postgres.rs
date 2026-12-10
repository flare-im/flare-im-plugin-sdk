use crate::{
    KitError,
    database::{self, PoolSettings},
    migration::Migrations,
};
use sqlx::{
    AssertSqlSafe, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use uuid::Uuid;

/// One disposable database and restricted login. Use an admin URL whose
/// account may create databases and roles. Call `cleanup` after the test.
pub struct TestDatabase {
    admin: PgPool,
    name: String,
    role: String,
    pub owner: PgPool,
    pub runtime: PgPool,
}

impl TestDatabase {
    pub async fn provision(
        admin_url: &str,
        schema: &str,
        migrations: &Migrations,
    ) -> Result<Self, KitError> {
        let options: PgConnectOptions = admin_url.parse()?;
        let admin = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options.clone())
            .await?;
        let nonce = Uuid::new_v4().simple().to_string();
        let name = format!("flare_plugin_test_{nonce}");
        let role = format!("flare_plugin_rt_{nonce}");
        let password = Uuid::new_v4().simple().to_string();
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await?;
        let pools = Self::open(&admin, options, &name, &role, &password, schema, migrations).await;
        match pools {
            Ok((owner, runtime)) => Ok(Self {
                admin,
                name,
                role,
                owner,
                runtime,
            }),
            Err(error) => {
                drop_fixture(&admin, &name, &role).await?;
                Err(error)
            }
        }
    }

    async fn open(
        admin: &PgPool,
        options: PgConnectOptions,
        name: &str,
        role: &str,
        password: &str,
        schema: &str,
        migrations: &Migrations,
    ) -> Result<(PgPool, PgPool), KitError> {
        sqlx::query(AssertSqlSafe(format!(
            "COMMENT ON DATABASE {name} IS 'flare-plugin-owned/v1'"
        )))
        .execute(admin)
        .await?;
        sqlx::query(AssertSqlSafe(format!(
            "CREATE ROLE {role} LOGIN PASSWORD '{password}'"
        )))
        .execute(admin)
        .await?;
        let options = options.database(name);
        let owner = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options.clone())
            .await?;
        migrations.apply(&owner).await?;
        migrations.grant(&owner, role).await?;
        let runtime_options = database::bind_options(
            options.username(role).password(password),
            PoolSettings::new(schema),
        )?;
        let runtime = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(runtime_options)
            .await?;
        migrations.check(&runtime).await?;
        Ok((owner, runtime))
    }

    pub async fn cleanup(self) -> Result<(), KitError> {
        self.runtime.close().await;
        self.owner.close().await;
        drop_fixture(&self.admin, &self.name, &self.role).await
    }
}

async fn drop_fixture(admin: &PgPool, name: &str, role: &str) -> Result<(), KitError> {
    sqlx::query(AssertSqlSafe(format!("DROP DATABASE {name} WITH (FORCE)")))
        .execute(admin)
        .await?;
    sqlx::query(AssertSqlSafe(format!("DROP ROLE IF EXISTS {role}")))
        .execute(admin)
        .await?;
    Ok(())
}
