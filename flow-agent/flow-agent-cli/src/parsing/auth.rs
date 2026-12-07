use flow_agent_core::{
    AuthLoginMode, OPENAI_CODEX_PROVIDER_ID, OPENAI_COMPATIBLE_PROVIDER_ID, RuntimeError,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthProvider {
    OpenAiCodex,
    OpenAiCompatible,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum AuthLogin {
    Subscription(AuthLoginMode),
    ApiKey { base_url: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum AuthCommand {
    Login(AuthLogin),
    Status(AuthProvider),
    Logout(AuthProvider),
}

pub(super) fn usage_commands() -> [String; 6] {
    [
        format!("flow auth login {OPENAI_CODEX_PROVIDER_ID} <--browser|--device>"),
        format!(
            "flow auth login {OPENAI_COMPATIBLE_PROVIDER_ID} --base-url <URL> --api-key (the key is read from standard input)"
        ),
        format!("flow auth status {OPENAI_CODEX_PROVIDER_ID}"),
        format!("flow auth status {OPENAI_COMPATIBLE_PROVIDER_ID}"),
        format!("flow auth logout {OPENAI_CODEX_PROVIDER_ID}"),
        format!("flow auth logout {OPENAI_COMPATIBLE_PROVIDER_ID}"),
    ]
}

pub(crate) fn auth_args(args: &[String]) -> Result<AuthCommand, RuntimeError> {
    match args {
        [auth, login, provider, mode]
            if auth == "auth" && login == "login" && provider == OPENAI_CODEX_PROVIDER_ID =>
        {
            match mode.as_str() {
                "--browser" => Ok(AuthCommand::Login(AuthLogin::Subscription(
                    AuthLoginMode::Browser,
                ))),
                "--device" => Ok(AuthCommand::Login(AuthLogin::Subscription(
                    AuthLoginMode::Device,
                ))),
                _ => Err(RuntimeError::Usage(
                    "unknown authentication login mode; use --browser or --device".to_owned(),
                )),
            }
        }
        [auth, login, provider, base_flag, base_url, key_flag]
            if auth == "auth"
                && login == "login"
                && provider == OPENAI_COMPATIBLE_PROVIDER_ID
                && base_flag == "--base-url"
                && key_flag == "--api-key" =>
        {
            Ok(AuthCommand::Login(AuthLogin::ApiKey {
                base_url: base_url.clone(),
            }))
        }
        [auth, login, provider, base_flag, _, key_flag, _]
            if auth == "auth"
                && login == "login"
                && provider == OPENAI_COMPATIBLE_PROVIDER_ID
                && base_flag == "--base-url"
                && key_flag == "--api-key" =>
        {
            Err(RuntimeError::Usage(
                "the API key is read from standard input, not from arguments".to_owned(),
            ))
        }
        [auth, status, provider] if auth == "auth" && status == "status" => {
            Ok(AuthCommand::Status(auth_provider(provider)?))
        }
        [auth, logout, provider] if auth == "auth" && logout == "logout" => {
            Ok(AuthCommand::Logout(auth_provider(provider)?))
        }
        _ => Err(usage_error()),
    }
}

fn auth_provider(provider: &str) -> Result<AuthProvider, RuntimeError> {
    match provider {
        OPENAI_CODEX_PROVIDER_ID => Ok(AuthProvider::OpenAiCodex),
        OPENAI_COMPATIBLE_PROVIDER_ID => Ok(AuthProvider::OpenAiCompatible),
        _ => Err(usage_error()),
    }
}

fn usage_error() -> RuntimeError {
    RuntimeError::Usage(format!("usage: {}", usage_commands().join(" | ")))
}

#[cfg(test)]
mod tests {
    use super::{RuntimeError, auth_args};

    #[test]
    fn unknown_login_mode_error_never_echoes_the_argument() {
        let error = auth_args(
            &["auth", "login", "openai-codex", "--api-key=sk-fixture"].map(str::to_owned),
        )
        .expect_err("an unknown login mode is rejected");
        let RuntimeError::Usage(message) = error else {
            panic!("expected a usage error");
        };
        assert!(!message.contains("sk-fixture"), "{message}");
        assert_eq!(
            message,
            "unknown authentication login mode; use --browser or --device"
        );
    }
}
