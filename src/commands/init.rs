use crate::{
    crypto::encrypt_private_key,
    entry::{repository::DiariaMetaRepository, version02},
    manifest::Manifest,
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

        let (private_key, public_key) = version02::generate_keypair();
        let private_key_bytes = version02::serialize_private_key(&private_key);
        let public_key_bytes = version02::serialize_public_key(&public_key);
        let cipher_key = encrypt_private_key(password.as_str(), &private_key_bytes);

        self.repo.store_private_key_raw(&cipher_key.serialize())?;
        self.repo.store_public_key_raw(&public_key_bytes)?;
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
