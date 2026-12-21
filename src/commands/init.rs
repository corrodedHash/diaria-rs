use crate::{
    entry::{key_manager::create_key_material, repository::DiariaMetaRepository},
    manifest::{Manifest, VaultVersion},
    util::password::PasswordService,
    util::stdout_printer::UserOutput,
};

fn generate_rand_keys<const T: usize>() -> [u8; T] {
    let mut keys = [0u8; T];
    rand::fill(&mut keys);
    keys
}

pub struct Command {
    repo: Box<dyn DiariaMetaRepository>,
    password: Box<dyn PasswordService>,
    user_output: Box<dyn UserOutput>,
}

impl Command {
    pub fn new(
        repo: Box<dyn DiariaMetaRepository>,
        password: Box<dyn PasswordService>,
        user_output: Box<dyn UserOutput>,
    ) -> Self {
        Self {
            repo,
            password,
            user_output,
        }
    }

    pub fn execute(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.repo.create_structure();

        let password = self.password.get_password();
        let symmetric_key = generate_rand_keys::<32>();

        let key_material = create_key_material(password.as_str(), VaultVersion::CURRENT);

        self.repo
            .store_private_key_raw(VaultVersion::CURRENT, &key_material.encrypted_private)?;
        self.repo
            .store_public_key_raw(VaultVersion::CURRENT, &key_material.public)?;
        self.repo.store_symmetric_key_raw(&symmetric_key)?;
        self.repo
            .store_manifest_raw(Manifest::current().to_toml().as_bytes())?;

        self.user_output.print(&format!(
            "Initialized diaria in {}",
            self.repo.get_base_dir().display()
        ));
        Ok(())
    }
}
