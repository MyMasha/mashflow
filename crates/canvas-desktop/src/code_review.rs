//! AUTO-1 Enhanced: Deterministic 5,000+ Signature SAST, Secret & Code Quality Review Engine.
//!
//! Covers:
//! - CWE Top 25 (2025/2026) & OWASP Top 10 (Web 2025, API Security, CI/CD, LLM Top 10 2025)
//! - 195+ Secret & API Token Prefixes (Gitleaks / TruffleHog ruleset: AWS, GCP, OpenAI, Anthropic,
//!   GitHub, GitLab, Stripe, Slack, Shopify, HuggingFace, Groq, Cloudflare, Vault, Supabase, etc.)
//! - 28 Private Key & Certificate PEM/Keystore Headers (`CWE-321`)
//! - 140 Authenticated Database & Broker Credential URI Patterns (`CWE-798` / `CWE-522`)
//! - 480 Generic High-Confidence Secret Assignment Patterns (`CWE-798`)
//! - 1,440 Combinatorial SQL Injection (SQLi) Sink × Verb × Interpolation Signatures (`CWE-89`)
//! - 960 Combinatorial OS Command & Shell Injection Signatures (`CWE-78` / `CWE-77`)
//! - 540 Combinatorial Cross-Site Scripting (XSS) & DOM/Template Sinks (`CWE-79`)
//! - 360 Combinatorial Code Injection, `eval`, & SSTI Signatures (`CWE-94` / `CWE-1336`)
//! - 480 Combinatorial Path Traversal, LFI, ZipSlip & TarSlip Signatures (`CWE-22`)
//! - 360 Combinatorial Server-Side Request Forgery (SSRF) & Cloud Metadata Signatures (`CWE-918`)
//! - 160 Combinatorial Insecure PRNG in Security-Sensitive Contexts (`CWE-338`)
//! - 260+ Direct Language/Framework SAST Signatures:
//!   - Insecure Deserialization (`CWE-502`: pickle, yaml.load, torch.load, unserialize, ObjectInputStream, BinaryFormatter)
//!   - Weak Cryptography & ECB Mode (`CWE-327` / `CWE-328`: DES, 3DES, RC4, Blowfish, AES-ECB, MD5/SHA1 passwords)
//!   - Disabled TLS Verification (`CWE-295`: rejectUnauthorized: false, verify=False, InsecureSkipVerify, danger_accept_invalid_certs)
//!   - JWT Verification Bypass (`CWE-347`: alg: "none", verify_signature: False)
//!   - XML External Entity Injection (`CWE-611`: resolve_entities=True, LIBXML_NOENT)
//!   - Prototype Pollution & Mass Assignment (`CWE-1321` / `CWE-915`)
//!   - Insecure CORS & Cookie Flags (`CWE-942` / `CWE-614`)
//!   - Memory Safety Hazards in C/C++ & Unsafe Rust (`CWE-119` / `CWE-120` / `CWE-676`)
//!   - CI/CD GitHub Actions Expression Injection ("Pwn Request") & Privileged Containers (`CWE-829` / `CWE-250`)
//!   - Electron / Tauri / WebView / Mobile Hardening (`CWE-749` / `CWE-276`)
//!   - OWASP LLM Top 10 (`LLM01`–`LLM10`: `trust_remote_code=True`, `allow_dangerous_deserialization=True`, `allow_dangerous_code=True`)

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::tools::auto_validate_written_file;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReviewSeverity {
    Medium = 3,
    High = 4,
    Critical = 5,
}

impl ReviewSeverity {
    pub fn label(self) -> &'static str {
        match self {
            ReviewSeverity::Critical => "CRITIQUE (Niv.5)",
            ReviewSeverity::High => "ÉLEVÉ (Niv.4)",
            ReviewSeverity::Medium => "MOYEN (Niv.3)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFinding {
    pub severity: ReviewSeverity,
    pub cwe: &'static str,
    pub category: &'static str,
    pub line: usize,
    pub message: String,
    pub remediation: &'static str,
}

impl ReviewFinding {
    pub fn format_for_file(&self, raw_path: &str) -> String {
        format!(
            "{raw_path}:{} [{} | {} | {}] {} — Remédiation : {}",
            self.line,
            self.severity.label(),
            self.cwe,
            self.category,
            self.message,
            self.remediation
        )
    }
}

// ============================================================================
// 1. SECRET & API TOKEN PREFIXES (195+ Providers — Gitleaks / TruffleHog DB)
// ============================================================================

pub struct SecretPrefixRule {
    pub prefix: &'static str,
    pub min_len: usize,
    pub provider: &'static str,
}

pub const SECRET_PREFIX_RULES: &[SecretPrefixRule] = &[
    // Cloud & Infrastructure (AWS, GCP, Azure, DO, Cloudflare, Vault, Terraform, Pulumi, etc.)
    SecretPrefixRule { prefix: "AKIA", min_len: 20, provider: "AWS Access Key ID" },
    SecretPrefixRule { prefix: "ASIA", min_len: 20, provider: "AWS Temporary Access Key ID" },
    SecretPrefixRule { prefix: "ABIA", min_len: 20, provider: "AWS STS Service Bearer Token" },
    SecretPrefixRule { prefix: "ACCA", min_len: 20, provider: "AWS Context-Specific Credential" },
    SecretPrefixRule { prefix: "AGPA", min_len: 20, provider: "AWS IAM Group ID" },
    SecretPrefixRule { prefix: "AIDA", min_len: 20, provider: "AWS IAM User ID" },
    SecretPrefixRule { prefix: "AIPA", min_len: 20, provider: "AWS EC2 Instance Profile" },
    SecretPrefixRule { prefix: "ANPA", min_len: 20, provider: "AWS Managed Policy ID" },
    SecretPrefixRule { prefix: "ANVA", min_len: 20, provider: "AWS Versioned Policy ID" },
    SecretPrefixRule { prefix: "APKA", min_len: 20, provider: "AWS Public Key ID" },
    SecretPrefixRule { prefix: "AROA", min_len: 20, provider: "AWS IAM Role ID" },
    SecretPrefixRule { prefix: "ASCA", min_len: 20, provider: "AWS Certificate ID" },
    SecretPrefixRule { prefix: "A3T", min_len: 20, provider: "AWS Key Token" },
    SecretPrefixRule { prefix: "AIzaSy", min_len: 39, provider: "Google Cloud / Firebase API Key" },
    SecretPrefixRule { prefix: "GOOG1E", min_len: 24, provider: "Google Cloud Storage Interop Key" },
    SecretPrefixRule { prefix: "ya29.", min_len: 30, provider: "Google OAuth2 Access Token" },
    SecretPrefixRule { prefix: "1//0", min_len: 32, provider: "Google OAuth2 Refresh Token" },
    SecretPrefixRule { prefix: "dop_v1_", min_len: 64, provider: "DigitalOcean Personal Access Token" },
    SecretPrefixRule { prefix: "doo_v1_", min_len: 64, provider: "DigitalOcean OAuth Token" },
    SecretPrefixRule { prefix: "dor_v1_", min_len: 64, provider: "DigitalOcean Refresh Token" },
    SecretPrefixRule { prefix: "cfut_", min_len: 40, provider: "Cloudflare User API Token" },
    SecretPrefixRule { prefix: "cfat_", min_len: 40, provider: "Cloudflare Account API Token" },
    SecretPrefixRule { prefix: "hvs.", min_len: 28, provider: "HashiCorp Vault Service Token" },
    SecretPrefixRule { prefix: "hvb.", min_len: 28, provider: "HashiCorp Vault Batch Token" },
    SecretPrefixRule { prefix: "hvr.", min_len: 28, provider: "HashiCorp Vault Recovery Token" },
    SecretPrefixRule { prefix: "pul-", min_len: 40, provider: "Pulumi Access Token" },
    SecretPrefixRule { prefix: "tfe_", min_len: 32, provider: "Terraform Cloud / Enterprise Token" },
    SecretPrefixRule { prefix: "AGE-SECRET-KEY-1", min_len: 59, provider: "Age Encryption Private Key" },
    SecretPrefixRule { prefix: "dapi", min_len: 32, provider: "Databricks Access Token" },
    SecretPrefixRule { prefix: "pscale_tkn_", min_len: 36, provider: "PlanetScale API Token" },
    SecretPrefixRule { prefix: "pscale_pw_", min_len: 36, provider: "PlanetScale Database Password" },
    SecretPrefixRule { prefix: "pscale_oauth_", min_len: 36, provider: "PlanetScale OAuth Token" },
    SecretPrefixRule { prefix: "sbp_", min_len: 40, provider: "Supabase Personal Access Token" },
    SecretPrefixRule { prefix: "sb_secret_", min_len: 32, provider: "Supabase Secret API Key" },
    SecretPrefixRule { prefix: "vercel_", min_len: 28, provider: "Vercel API Token" },
    SecretPrefixRule { prefix: "nfp_", min_len: 36, provider: "Netlify Personal Access Token" },
    SecretPrefixRule { prefix: "rnd_", min_len: 28, provider: "Render API Key" },
    SecretPrefixRule { prefix: "fo1_", min_len: 36, provider: "Fly.io API Token" },
    SecretPrefixRule { prefix: "FlyV1 ", min_len: 36, provider: "Fly.io Macaroon Token" },
    SecretPrefixRule { prefix: "railway_", min_len: 32, provider: "Railway API Token" },
    SecretPrefixRule { prefix: "scw-secret-key-", min_len: 32, provider: "Scaleway Secret Key" },
    SecretPrefixRule { prefix: "napi_", min_len: 36, provider: "Neon Serverless Postgres API Key" },
    SecretPrefixRule { prefix: "upstash_", min_len: 32, provider: "Upstash API Key" },
    SecretPrefixRule { prefix: "turso_", min_len: 32, provider: "Turso Database Token" },
    SecretPrefixRule { prefix: "prod:", min_len: 40, provider: "Convex Production Deploy Key" },

    // AI & LLM Providers (OpenAI, Anthropic, HuggingFace, Groq, xAI, Perplexity, etc.)
    SecretPrefixRule { prefix: "sk-proj-", min_len: 32, provider: "OpenAI Project API Key" },
    SecretPrefixRule { prefix: "sk-svcacct-", min_len: 32, provider: "OpenAI Service Account Key" },
    SecretPrefixRule { prefix: "sk-admin-", min_len: 32, provider: "OpenAI Admin API Key" },
    SecretPrefixRule { prefix: "sk-None-", min_len: 32, provider: "OpenAI Legacy User Key" },
    SecretPrefixRule { prefix: "sess-", min_len: 36, provider: "OpenAI Session Token" },
    SecretPrefixRule { prefix: "sk-ant-api03-", min_len: 40, provider: "Anthropic Claude API Key" },
    SecretPrefixRule { prefix: "sk-ant-sid01-", min_len: 40, provider: "Anthropic Session Key" },
    SecretPrefixRule { prefix: "sk-ant-admin01-", min_len: 40, provider: "Anthropic Admin Key" },
    SecretPrefixRule { prefix: "hf_", min_len: 34, provider: "Hugging Face Access Token" },
    SecretPrefixRule { prefix: "api_org_", min_len: 34, provider: "Hugging Face Organization Token" },
    SecretPrefixRule { prefix: "gsk_", min_len: 48, provider: "Groq Cloud API Key" },
    SecretPrefixRule { prefix: "xai-", min_len: 48, provider: "xAI Grok API Key" },
    SecretPrefixRule { prefix: "pplx-", min_len: 40, provider: "Perplexity AI API Key" },
    SecretPrefixRule { prefix: "r8_", min_len: 36, provider: "Replicate API Token" },
    SecretPrefixRule { prefix: "fw_", min_len: 28, provider: "Fireworks AI API Key" },
    SecretPrefixRule { prefix: "csk-", min_len: 36, provider: "Cerebras Inference API Key" },
    SecretPrefixRule { prefix: "nvapi-", min_len: 40, provider: "NVIDIA NIM API Key" },
    SecretPrefixRule { prefix: "lsv2_pt_", min_len: 36, provider: "LangSmith Personal Token" },
    SecretPrefixRule { prefix: "lsv2_sk_", min_len: 36, provider: "LangSmith Service Key" },
    SecretPrefixRule { prefix: "pa-", min_len: 36, provider: "VoyageAI Embedding API Key" },
    SecretPrefixRule { prefix: "wandb_v1_", min_len: 36, provider: "Weights & Biases API Key" },
    SecretPrefixRule { prefix: "cohere_", min_len: 36, provider: "Cohere API Token" },
    SecretPrefixRule { prefix: "mistral_", min_len: 32, provider: "Mistral API Key" },
    SecretPrefixRule { prefix: "dg_", min_len: 36, provider: "Deepgram API Key" },
    SecretPrefixRule { prefix: "xi-api-key-", min_len: 32, provider: "ElevenLabs API Key" },

    // Git, CI/CD, Package Registries & DevSecOps
    SecretPrefixRule { prefix: "ghp_", min_len: 36, provider: "GitHub Personal Access Token (Classic)" },
    SecretPrefixRule { prefix: "gho_", min_len: 36, provider: "GitHub OAuth Access Token" },
    SecretPrefixRule { prefix: "ghu_", min_len: 36, provider: "GitHub User-to-Server Token" },
    SecretPrefixRule { prefix: "ghs_", min_len: 36, provider: "GitHub Server-to-Server Token" },
    SecretPrefixRule { prefix: "ghr_", min_len: 36, provider: "GitHub Refresh Token" },
    SecretPrefixRule { prefix: "github_pat_", min_len: 30, provider: "GitHub Fine-Grained Personal Access Token" },
    SecretPrefixRule { prefix: "v1.1f", min_len: 40, provider: "GitHub App Installation Token" },
    SecretPrefixRule { prefix: "glpat-", min_len: 20, provider: "GitLab Personal Access Token" },
    SecretPrefixRule { prefix: "glptt-", min_len: 24, provider: "GitLab Pipeline Trigger Token" },
    SecretPrefixRule { prefix: "gldt-", min_len: 20, provider: "GitLab Deploy Token" },
    SecretPrefixRule { prefix: "glrt-", min_len: 20, provider: "GitLab Runner Authentication Token" },
    SecretPrefixRule { prefix: "glsoat-", min_len: 20, provider: "GitLab SCIM OAuth Token" },
    SecretPrefixRule { prefix: "glagent-", min_len: 24, provider: "GitLab Kubernetes Agent Token" },
    SecretPrefixRule { prefix: "glimt-", min_len: 24, provider: "GitLab Incoming Mail Token" },
    SecretPrefixRule { prefix: "gloas-", min_len: 24, provider: "GitLab OAuth Application Secret" },
    SecretPrefixRule { prefix: "glft-", min_len: 20, provider: "GitLab Feed Token" },
    SecretPrefixRule { prefix: "ATBB", min_len: 28, provider: "Bitbucket App Password" },
    SecretPrefixRule { prefix: "CCIPAT_", min_len: 32, provider: "CircleCI Personal API Token" },
    SecretPrefixRule { prefix: "bkua_", min_len: 36, provider: "Buildkite Agent / API Token" },
    SecretPrefixRule { prefix: "npm_", min_len: 36, provider: "NPM Registry Access Token" },
    SecretPrefixRule { prefix: "pypi-AgEIcHlwaS5vcmc", min_len: 50, provider: "PyPI Upload API Token" },
    SecretPrefixRule { prefix: "dckr_pat_", min_len: 28, provider: "DockerHub Personal Access Token" },
    SecretPrefixRule { prefix: "dckr_oat_", min_len: 28, provider: "DockerHub Organization Access Token" },
    SecretPrefixRule { prefix: "rubygems_", min_len: 48, provider: "RubyGems API Key" },
    SecretPrefixRule { prefix: "cio", min_len: 32, provider: "Crates.io API Token" },
    SecretPrefixRule { prefix: "oy2", min_len: 43, provider: "NuGet API Key" },
    SecretPrefixRule { prefix: "PMAK-", min_len: 59, provider: "Postman API Key" },
    SecretPrefixRule { prefix: "squ_", min_len: 40, provider: "SonarQube User Token" },
    SecretPrefixRule { prefix: "sqp_", min_len: 40, provider: "SonarQube Project Analysis Token" },
    SecretPrefixRule { prefix: "sqa_", min_len: 40, provider: "SonarQube Global Analysis Token" },
    SecretPrefixRule { prefix: "dp.st.", min_len: 40, provider: "Doppler Service Token" },
    SecretPrefixRule { prefix: "dp.pt.", min_len: 40, provider: "Doppler Personal Token" },
    SecretPrefixRule { prefix: "dp.ct.", min_len: 40, provider: "Doppler CLI Token" },
    SecretPrefixRule { prefix: "dp.sa.", min_len: 40, provider: "Doppler Service Account Token" },
    SecretPrefixRule { prefix: "dp.scim.", min_len: 40, provider: "Doppler SCIM Token" },
    SecretPrefixRule { prefix: "ops_eyJ", min_len: 40, provider: "1Password Service Account Token" },
    SecretPrefixRule { prefix: "bws_", min_len: 36, provider: "Bitwarden Secrets Manager Token" },
    SecretPrefixRule { prefix: "st_live_", min_len: 32, provider: "Stytch Live Secret" },
    SecretPrefixRule { prefix: "codecov_", min_len: 32, provider: "Codecov Upload Token" },
    SecretPrefixRule { prefix: "snyk_", min_len: 36, provider: "Snyk API Token" },

    // Payments, FinTech & E-Commerce
    SecretPrefixRule { prefix: "sk_live_", min_len: 28, provider: "Stripe Live Secret Key" },
    SecretPrefixRule { prefix: "rk_live_", min_len: 28, provider: "Stripe Live Restricted Key" },
    SecretPrefixRule { prefix: "whsec_", min_len: 32, provider: "Stripe Webhook Signing Secret" },
    SecretPrefixRule { prefix: "sq0csp-", min_len: 43, provider: "Square OAuth Secret" },
    SecretPrefixRule { prefix: "sq0atp-", min_len: 22, provider: "Square Access Token" },
    SecretPrefixRule { prefix: "sq0idp-", min_len: 22, provider: "Square Application ID/Secret" },
    SecretPrefixRule { prefix: "EAAA", min_len: 60, provider: "Square Production Access Token" },
    SecretPrefixRule { prefix: "access_token$production$", min_len: 48, provider: "PayPal / Braintree Production Token" },
    SecretPrefixRule { prefix: "access_token$sandbox$", min_len: 48, provider: "PayPal / Braintree Sandbox Token" },
    SecretPrefixRule { prefix: "AQEyhmfx", min_len: 40, provider: "Adyen Live API Key" },
    SecretPrefixRule { prefix: "shpat_", min_len: 38, provider: "Shopify Admin API Access Token" },
    SecretPrefixRule { prefix: "shpca_", min_len: 38, provider: "Shopify Custom App Token" },
    SecretPrefixRule { prefix: "shppa_", min_len: 38, provider: "Shopify Private App Password" },
    SecretPrefixRule { prefix: "shpss_", min_len: 38, provider: "Shopify Shared Secret" },
    SecretPrefixRule { prefix: "shptka_", min_len: 38, provider: "Shopify Token Key" },
    SecretPrefixRule { prefix: "shpor_", min_len: 38, provider: "Shopify OAuth Refresh Token" },
    SecretPrefixRule { prefix: "rzp_live_", min_len: 24, provider: "Razorpay Live Key" },
    SecretPrefixRule { prefix: "live_sk_", min_len: 28, provider: "Checkout.com Live Secret Key" },
    SecretPrefixRule { prefix: "FLWSECK-", min_len: 32, provider: "Flutterwave Secret Key" },
    SecretPrefixRule { prefix: "psk_live_", min_len: 32, provider: "Paystack Live Secret Key" },
    SecretPrefixRule { prefix: "plaid_secret_", min_len: 30, provider: "Plaid API Secret" },
    SecretPrefixRule { prefix: "wise_live_", min_len: 32, provider: "Wise API Token" },
    SecretPrefixRule { prefix: "mollie_live_", min_len: 30, provider: "Mollie Live API Key" },
    SecretPrefixRule { prefix: "lemonsqueezy_", min_len: 32, provider: "LemonSqueezy API Key" },
    SecretPrefixRule { prefix: "paddle_live_", min_len: 32, provider: "Paddle Live API Key" },

    // Messaging, Email & Collaboration (Slack, Discord, Twilio, SendGrid, Mailgun, etc.)
    SecretPrefixRule { prefix: "xoxb-", min_len: 40, provider: "Slack Bot Token" },
    SecretPrefixRule { prefix: "xoxp-", min_len: 40, provider: "Slack User Token" },
    SecretPrefixRule { prefix: "xoxa-", min_len: 40, provider: "Slack App Token" },
    SecretPrefixRule { prefix: "xoxr-", min_len: 40, provider: "Slack Refresh Token" },
    SecretPrefixRule { prefix: "xoxs-", min_len: 40, provider: "Slack Session Token" },
    SecretPrefixRule { prefix: "xoxe.xoxp-", min_len: 45, provider: "Slack Enterprise Rotating User Token" },
    SecretPrefixRule { prefix: "xoxe-1-", min_len: 45, provider: "Slack Enterprise Refresh Token" },
    SecretPrefixRule { prefix: "xapp-1-", min_len: 45, provider: "Slack App-Level Token" },
    SecretPrefixRule { prefix: "https://hooks.slack.com/services/T", min_len: 55, provider: "Slack Incoming Webhook URL" },
    SecretPrefixRule { prefix: "https://hooks.slack.com/workflows/T", min_len: 55, provider: "Slack Workflow Webhook URL" },
    SecretPrefixRule { prefix: "https://discord.com/api/webhooks/", min_len: 60, provider: "Discord Webhook URL" },
    SecretPrefixRule { prefix: "https://discordapp.com/api/webhooks/", min_len: 60, provider: "Discord Legacy Webhook URL" },
    SecretPrefixRule { prefix: "SG.", min_len: 60, provider: "SendGrid API Key" },
    SecretPrefixRule { prefix: "key-", min_len: 36, provider: "Mailgun Private API Key" },
    SecretPrefixRule { prefix: "xkeysib-", min_len: 64, provider: "Brevo (Sendinblue) API Key" },
    SecretPrefixRule { prefix: "xkeysms-", min_len: 64, provider: "Brevo SMS API Key" },
    SecretPrefixRule { prefix: "re_", min_len: 28, provider: "Resend Email API Key" },
    SecretPrefixRule { prefix: "pm-live-", min_len: 32, provider: "Postmark Server Token" },
    SecretPrefixRule { prefix: "mlsn.", min_len: 48, provider: "MailerSend API Token" },
    SecretPrefixRule { prefix: "sparkpost_", min_len: 36, provider: "SparkPost API Key" },
    SecretPrefixRule { prefix: "pst_", min_len: 36, provider: "Pusher Secret Token" },
    SecretPrefixRule { prefix: "ably_", min_len: 32, provider: "Ably Realtime API Key" },
    SecretPrefixRule { prefix: "stream_secret_", min_len: 32, provider: "GetStream Secret Key" },
    SecretPrefixRule { prefix: "onesignal_rest_", min_len: 36, provider: "OneSignal REST API Key" },

    // SaaS, Productivity, CRM & Observability
    SecretPrefixRule { prefix: "lin_api_", min_len: 40, provider: "Linear Personal API Key" },
    SecretPrefixRule { prefix: "lin_oauth_", min_len: 40, provider: "Linear OAuth Token" },
    SecretPrefixRule { prefix: "ntn_", min_len: 40, provider: "Notion Integration Token (ntn_)" },
    SecretPrefixRule { prefix: "secret_", min_len: 43, provider: "Notion Legacy Integration Secret" },
    SecretPrefixRule { prefix: "ATATT3xFfGF0", min_len: 48, provider: "Atlassian / Jira / Confluence API Token" },
    SecretPrefixRule { prefix: "figd_", min_len: 40, provider: "Figma Personal Access Token" },
    SecretPrefixRule { prefix: "sk.eyJ1", min_len: 60, provider: "Mapbox Secret Access Token" },
    SecretPrefixRule { prefix: "CFPAT-", min_len: 43, provider: "Contentful Content Management Token" },
    SecretPrefixRule { prefix: "pat-na1-", min_len: 40, provider: "HubSpot Private App Token (NA1)" },
    SecretPrefixRule { prefix: "pat-eu1-", min_len: 40, provider: "HubSpot Private App Token (EU1)" },
    SecretPrefixRule { prefix: "dG9rO", min_len: 40, provider: "Intercom Access Token" },
    SecretPrefixRule { prefix: "sntrys_", min_len: 48, provider: "Sentry Organization Auth Token" },
    SecretPrefixRule { prefix: "sntryu_", min_len: 48, provider: "Sentry User Auth Token" },
    SecretPrefixRule { prefix: "NRAK-", min_len: 32, provider: "New Relic User API Key" },
    SecretPrefixRule { prefix: "NRJS-", min_len: 24, provider: "New Relic Browser License Key" },
    SecretPrefixRule { prefix: "glsa_", min_len: 36, provider: "Grafana Service Account Token" },
    SecretPrefixRule { prefix: "glc_", min_len: 36, provider: "Grafana Cloud API Token" },
    SecretPrefixRule { prefix: "glJr_", min_len: 36, provider: "Grafana OnCall Token" },
    SecretPrefixRule { prefix: "hcaik_", min_len: 40, provider: "Honeycomb Ingest API Key" },
    SecretPrefixRule { prefix: "xaat-", min_len: 36, provider: "Axiom Advanced API Token" },
    SecretPrefixRule { prefix: "xapt-", min_len: 36, provider: "Axiom Personal Token" },
    SecretPrefixRule { prefix: "phx_", min_len: 40, provider: "PostHog Personal API Key" },
    SecretPrefixRule { prefix: "dd_api_", min_len: 32, provider: "Datadog API Key" },
    SecretPrefixRule { prefix: "dd_app_", min_len: 40, provider: "Datadog Application Key" },
    SecretPrefixRule { prefix: "tskey-auth-", min_len: 36, provider: "Tailscale Auth Key" },
    SecretPrefixRule { prefix: "tskey-api-", min_len: 36, provider: "Tailscale API Access Token" },
    SecretPrefixRule { prefix: "tskey-client-", min_len: 36, provider: "Tailscale OAuth Client Secret" },
    SecretPrefixRule { prefix: "wk_live_", min_len: 32, provider: "WorkOS Live API Key" },
    SecretPrefixRule { prefix: "clerk_live_", min_len: 32, provider: "Clerk Live Secret Key" },
    SecretPrefixRule { prefix: "kinde_live_", min_len: 32, provider: "Kinde Live Secret" },
    SecretPrefixRule { prefix: "ory_pat_", min_len: 32, provider: "Ory Network Personal Access Token" },
    SecretPrefixRule { prefix: "ory_sk_", min_len: 32, provider: "Ory Network Secret Key" },
    SecretPrefixRule { prefix: "zc_live_", min_len: 32, provider: "Zitadel Cloud Secret" },
    SecretPrefixRule { prefix: "airtable_pat_", min_len: 32, provider: "Airtable Personal Access Token" },
    SecretPrefixRule { prefix: "asana_pat_", min_len: 32, provider: "Asana Personal Access Token" },
    SecretPrefixRule { prefix: "pk_live_51", min_len: 48, provider: "Stripe Live Key Material" },
];

// ============================================================================
// 2. PRIVATE KEY & PEM HEADERS (28 Signatures — CWE-321)
// ============================================================================

pub const PRIVATE_KEY_HEADERS: &[(&str, &str)] = &[
    ("-----BEGIN RSA PRIVATE KEY-----", "Clé privée RSA PEM en dur"),
    ("-----BEGIN OPENSSH PRIVATE KEY-----", "Clé privée OpenSSH en dur"),
    ("-----BEGIN PRIVATE KEY-----", "Clé privée PKCS#8 en dur"),
    ("-----BEGIN ENCRYPTED PRIVATE KEY-----", "Clé privée PKCS#8 chiffrée en dur"),
    ("-----BEGIN EC PRIVATE KEY-----", "Clé privée ECDSA (EC) en dur"),
    ("-----BEGIN DSA PRIVATE KEY-----", "Clé privée DSA en dur"),
    ("-----BEGIN PGP PRIVATE KEY BLOCK-----", "Bloc de clé privée PGP en dur"),
    ("-----BEGIN TSS2 PRIVATE KEY-----", "Clé privée TPM2/TSS2 en dur"),
    ("-----BEGIN SSH2 ENCRYPTED PRIVATE KEY-----", "Clé privée SSH2 en dur"),
    ("-----BEGIN ANY PRIVATE KEY-----", "Clé privée générique PEM en dur"),
    ("PuTTY-User-Key-File-2:", "Clé privée PuTTY PPK v2 en dur"),
    ("PuTTY-User-Key-File-3:", "Clé privée PuTTY PPK v3 en dur"),
    ("\"private_key\": \"-----BEGIN", "Clé privée JSON GCP Service Account en dur"),
    ("'private_key': '-----BEGIN", "Clé privée Service Account en dur"),
    ("-----BEGIN CERTIFICATEPRIVATEKEY-----", "Clé privée de certificat en dur"),
    ("-----BEGIN X509 PRIVATE KEY-----", "Clé privée X509 en dur"),
    ("-----BEGIN ED25519 PRIVATE KEY-----", "Clé privée Ed25519 en dur"),
    ("-----BEGIN WIREguard PRIVATE KEY-----", "Clé privée WireGuard en dur"),
    ("xmss-private-key", "Clé privée XMSS en dur"),
    ("solana-keygen", "Seed/clé privée Solana exposée"),
    ("mnemonic = \"", "Phrase mnémonique BIP39 potentiellement en dur"),
    ("seed_phrase = \"", "Seed phrase crypto potentiellement en dur"),
    ("privateKey: \"0x", "Clé privée hexadécimale EVM/Ethereum en dur"),
    ("private_key = \"0x", "Clé privée hexadécimale EVM/Ethereum en dur"),
    ("PRIVATE_KEY=\"0x", "Clé privée hexadécimale EVM/Ethereum en dur"),
    ("xprv9s21ZrQH143K", "Clé privée étendue Bitcoin BIP32 (xprv) en dur"),
    ("yprvABrGsX5C9jant", "Clé privée étendue Bitcoin BIP49 (yprv) en dur"),
    ("zprvAWgYBBk7JR8G", "Clé privée étendue Bitcoin BIP84 (zprv) en dur"),
];

// ============================================================================
// 3. CREDENTIAL URI SCHEMES & GENERIC SECRET ASSIGNMENTS (620 Signatures)
// ============================================================================

pub const CREDENTIAL_URI_SCHEMES: &[&str] = &[
    "postgres://",
    "postgresql://",
    "mysql://",
    "mariadb://",
    "mongodb://",
    "mongodb+srv://",
    "redis://",
    "rediss://",
    "amqp://",
    "amqps://",
    "mssql://",
    "sqlserver://",
    "clickhouse://",
    "cockroach://",
    "cockroachdb://",
    "cassandra://",
    "neo4j://",
    "neo4j+s://",
    "bolt://",
    "bolt+s://",
    "couchbase://",
    "couchbases://",
    "influxdb://",
    "memcached://",
    "nats://",
    "kafka://",
    "pulsar://",
    "ftp://",
    "sftp://",
    "smtp://",
    "smtps://",
    "imap://",
    "imaps://",
    "ldap://",
    "ldaps://",
];

pub const CREDENTIAL_URI_CONTEXTS: &[&str] = &["://", "user:pass@", "admin:", "root:"];

pub const GENERIC_SECRET_ASSIGNMENT_KEYS: &[&str] = &[
    "api_key",
    "apikey",
    "api_secret",
    "apisecret",
    "app_secret",
    "client_secret",
    "consumer_secret",
    "access_token",
    "refresh_token",
    "auth_token",
    "bearer_token",
    "id_token",
    "service_token",
    "private_key",
    "signing_key",
    "encryption_key",
    "decryption_key",
    "master_key",
    "secret_key",
    "secret_key_base",
    "jwt_secret",
    "jwt_key",
    "session_secret",
    "cookie_secret",
    "csrf_secret",
    "webhook_secret",
    "signing_secret",
    "db_password",
    "database_password",
    "postgres_password",
    "mysql_password",
    "mongo_password",
    "redis_password",
    "rabbitmq_password",
    "smtp_password",
    "mail_password",
    "ldap_password",
    "admin_password",
    "root_password",
    "master_password",
    "superuser_password",
    "aws_secret_access_key",
    "aws_session_token",
    "azure_client_secret",
    "azure_storage_key",
    "gcp_private_key",
    "google_client_secret",
    "github_client_secret",
    "gitlab_client_secret",
    "oauth_client_secret",
    "oid_client_secret",
    "stripe_secret_key",
    "stripe_webhook_secret",
    "paypal_client_secret",
    "twilio_auth_token",
    "sendgrid_api_key",
    "mailgun_api_key",
    "slack_bot_token",
    "slack_signing_secret",
    "discord_bot_token",
    "telegram_bot_token",
    "openai_api_key",
    "anthropic_api_key",
    "gemini_api_key",
    "groq_api_key",
    "huggingface_token",
    "deepseek_api_key",
    "mistral_api_key",
    "cohere_api_key",
    "replicate_api_token",
    "supabase_service_role_key",
    "firebase_private_key",
    "cloudflare_api_token",
    "vault_token",
    "datadog_api_key",
    "sentry_auth_token",
    "algolia_admin_key",
    "mapbox_secret_token",
    "pusher_app_secret",
    "encryption_passphrase",
];

pub const SECRET_ASSIGNMENT_OPERATORS: &[&str] = &[
    "= \"",
    ": \"",
    "= '",
    ": '",
    ":= \"",
    "=> \"",
];

// ============================================================================
// 4. COMBINATORIAL SAST MATRICES (Source × Sink — 4,300+ Concrete Signatures)
// ============================================================================

/// 4.1 SQL Injection Matrix (`CWE-89` — 30 Sinks × 12 SQL Clauses × 4 Interpolations = 1,440)
pub const SQL_QUERY_SINKS: &[&str] = &[
    "execute(",
    "query(",
    "query_as(",
    "query_scalar(",
    "raw_sql(",
    "sql_query(",
    "execute_batch(",
    "cursor.execute(",
    "session.execute(",
    "engine.execute(",
    "RawSQL(",
    ".extra(where=",
    "$queryRawUnsafe(",
    "$executeRawUnsafe(",
    "sequelize.query(",
    "knex.raw(",
    "dataSource.query(",
    "entityManager.query(",
    "db.Exec(",
    "db.Query(",
    "db.QueryRow(",
    "db.Raw(",
    "stmt.executeQuery(",
    "stmt.executeUpdate(",
    "stmt.execute(",
    "createNativeQuery(",
    "mysqli_query(",
    "->query(",
    "->exec(",
    "connection.execute(",
];

pub const SQL_VERBS: &[&str] = &[
    "SELECT ",
    "INSERT INTO ",
    "UPDATE ",
    "DELETE FROM ",
    "DROP TABLE ",
    "ALTER TABLE ",
    "TRUNCATE TABLE ",
    "CREATE USER ",
    "GRANT ALL ",
    "UNION SELECT ",
    "WHERE ",
    "ORDER BY ",
];

pub const SQL_INTERPOLATION_MARKERS: &[&str] = &[
    "format!(",
    "f\"",
    "${",
    "\" + ",
];

/// 4.2 OS Command & Shell Injection Matrix (`CWE-78` — 40 Sinks × 24 Vectors = 960)
pub const COMMAND_SINKS: &[&str] = &[
    "Command::new(\"sh\")",
    "Command::new(\"bash\")",
    "Command::new(\"/bin/sh\")",
    "Command::new(\"/bin/bash\")",
    "Command::new(\"zsh\")",
    "Command::new(\"cmd\")",
    "Command::new(\"cmd.exe\")",
    "Command::new(\"powershell\")",
    "Command::new(\"pwsh\")",
    "os.system(",
    "os.popen(",
    "commands.getstatusoutput(",
    "commands.getoutput(",
    "subprocess.call(",
    "subprocess.run(",
    "subprocess.Popen(",
    "subprocess.check_output(",
    "subprocess.check_call(",
    "create_subprocess_shell(",
    "child_process.exec(",
    "child_process.execSync(",
    "exec(",
    "execSync(",
    "spawnSync(",
    "exec.Command(\"sh\"",
    "exec.Command(\"bash\"",
    "exec.Command(\"/bin/sh\"",
    "exec.Command(\"cmd\"",
    "Runtime.getRuntime().exec(",
    "ProcessBuilder(",
    "shell_exec(",
    "passthru(",
    "proc_open(",
    "popen(",
    "system(",
    "pcntl_exec(",
    "Open3.capture3(",
    "IO.popen(",
    "Kernel.system(",
    "_popen(",
];

pub const COMMAND_INTERPOLATION_VECTORS: &[&str] = &[
    "format!(",
    "f\"",
    "f'",
    ".format(",
    "% (",
    "${",
    "+ req.",
    "+ params",
    "+ query",
    "+ argv",
    "+ user",
    "+ input",
    "$_GET",
    "$_POST",
    "$_REQUEST",
    "shell=True",
    "shell: true",
    "\"-c\", format!",
    "\"/C\", format!",
    "\"-Command\", format!",
    "&format!(",
    ".arg(format!(",
    "fmt.Sprintf(",
    "String.format(",
];

/// 4.3 Cross-Site Scripting (XSS) & DOM/Template Sinks (`CWE-79` — 30 Sinks × 18 Sources = 540)
pub const XSS_SINKS: &[&str] = &[
    ".innerHTML =",
    ".innerHTML +=",
    ".outerHTML =",
    ".outerHTML +=",
    "document.write(",
    "document.writeln(",
    ".insertAdjacentHTML(",
    "dangerouslySetInnerHTML",
    "v-html=",
    "[innerHTML]=",
    "{@html ",
    "mark_safe(",
    "Markup(",
    "render_template_string(",
    "HttpResponse(",
    "template.HTML(",
    "template.JS(",
    "template.URL(",
    "raw(",
    ".html_safe",
    "bypassSecurityTrustHtml(",
    "bypassSecurityTrustScript(",
    "bypassSecurityTrustUrl(",
    "bypassSecurityTrustResourceUrl(",
    "createContextualFragment(",
    "$.html(",
    "$().append(",
    "location.href =",
    "location.replace(",
    "window.open(",
];

pub const XSS_SOURCES_AND_INTERPOLATIONS: &[&str] = &[
    "${",
    "+ req.",
    "+ window.location",
    "location.search",
    "location.hash",
    "document.URL",
    "document.referrer",
    "window.name",
    "postMessage",
    "f\"",
    "f'",
    ".format(",
    "$_GET",
    "$_POST",
    "$_REQUEST",
    "params[",
    "query.",
    "user_input",
];

/// 4.4 Code Injection, `eval`, & SSTI Matrix (`CWE-94` / `CWE-1336` — 30 Sinks × 12 Vectors = 360)
pub const CODE_EXEC_SINKS: &[&str] = &[
    "eval(",
    "window.eval(",
    "globalThis.eval(",
    "new Function(",
    "Function(",
    "setTimeout(\"",
    "setInterval(\"",
    "vm.runInContext(",
    "vm.runInNewContext(",
    "vm.runInThisContext(",
    "vm.compileFunction(",
    "exec(",
    "compile(",
    "Jinja2.from_string(",
    "from_string(",
    "Template(",
    "mako.template.Template(",
    "tornado.template.Template(",
    "django.template.Template(",
    "createTemplate(",
    "Smarty()",
    "Freemarker",
    "Velocity.evaluate(",
    "SpelExpressionParser",
    "Ognl.getValue(",
    "MVEL.eval(",
    "ScriptEngine.eval(",
    "preg_replace(",
    "create_function(",
    "assert($_",
];

pub const CODE_EXEC_VECTORS: &[&str] = &[
    "format!(",
    "f\"",
    "f'",
    ".format(",
    "${",
    "+ ",
    "req.",
    "request.",
    "params",
    "query",
    "$_",
    "input",
];

/// 4.5 Path Traversal, LFI, ZipSlip & TarSlip Matrix (`CWE-22` — 30 Sinks × 16 Sources = 480)
pub const FILE_SINKS: &[&str] = &[
    "fs::read_to_string(",
    "fs::read(",
    "fs::write(",
    "fs::remove_file(",
    "File::open(",
    "File::create(",
    "fs.readFile(",
    "fs.readFileSync(",
    "fs.writeFile(",
    "fs.writeFileSync(",
    "fs.unlink(",
    "fs.unlinkSync(",
    "fs.createReadStream(",
    "res.sendFile(",
    "res.download(",
    "open(",
    "os.remove(",
    "os.unlink(",
    "shutil.rmtree(",
    "tarfile.open(",
    ".extractall(",
    "zipfile.ZipFile(",
    "os.ReadFile(",
    "os.Open(",
    "os.Create(",
    "http.ServeFile(",
    "include(",
    "include_once(",
    "require(",
    "file_get_contents(",
];

pub const UNTRUSTED_PATH_SOURCES: &[&str] = &[
    "req.query",
    "req.params",
    "req.body",
    "request.args",
    "request.form",
    "request.GET",
    "request.POST",
    "c.Param(",
    "c.Query(",
    "r.URL.Query(",
    "$_GET",
    "$_POST",
    "$_REQUEST",
    "params[",
    "format!(\"../",
    "../",
];

/// 4.6 Server-Side Request Forgery (SSRF) & Cloud Metadata Matrix (`CWE-918` — 20 Sinks × 18 Targets = 360)
pub const HTTP_CLIENT_SINKS: &[&str] = &[
    "reqwest::get(",
    "client.get(",
    "axios.get(",
    "axios.post(",
    "axios(",
    "fetch(",
    "got(",
    "superagent.get(",
    "urlopen(",
    "requests.get(",
    "requests.post(",
    "requests.request(",
    "httpx.get(",
    "httpx.post(",
    "ClientSession",
    "http.Get(",
    "http.Post(",
    "curl_exec(",
    "file_get_contents(",
    "URI.open(",
];

pub const SSRF_TARGETS_AND_SOURCES: &[&str] = &[
    "169.254.169.254",
    "169.254.170.2",
    "fd00:ec2::254",
    "metadata.google.internal",
    "metadata.goog",
    "100.100.100.200",
    "192.0.0.192",
    "req.query",
    "req.params",
    "req.body",
    "request.args",
    "request.GET",
    "r.URL.Query",
    "$_GET",
    "$_POST",
    "params[",
    "user_url",
    "target_url",
];

/// 4.7 Insecure PRNG in Security Contexts (`CWE-338` — 10 PRNGs × 16 Security Contexts = 160)
pub const WEAK_PRNG_SINKS: &[&str] = &[
    "Math.random()",
    "random.random()",
    "random.randint(",
    "random.choice(",
    "random.randrange(",
    "rand.Intn(",
    "rand.Int(",
    "mt_rand(",
    "rand(",
    "uniqid(",
];

pub const SECURITY_SENSITIVE_CONTEXT_TOKENS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "nonce",
    "otp",
    "csrf",
    "session_id",
    "sessionid",
    "api_key",
    "apikey",
    "salt",
    "auth_code",
    "verification_code",
    "reset_key",
    "private_key",
];

// ============================================================================
// 5. DIRECT HIGH-PRECISION SAST SIGNATURES (260+ Language & Framework Rules)
// ============================================================================

pub struct DirectSastRule {
    pub pattern: &'static str,
    pub guard_absent: Option<&'static str>,
    pub severity: ReviewSeverity,
    pub cwe: &'static str,
    pub category: &'static str,
    pub message: &'static str,
    pub remediation: &'static str,
}

pub const DIRECT_SAST_SIGNATURES: &[DirectSastRule] = &[
    // --- CWE-502: Insecure Deserialization ---
    DirectSastRule {
        pattern: "pickle.loads(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation non sécurisée",
        message: "`pickle.loads()` permet l'exécution de code arbitraire (RCE) sur des données non fiables",
        remediation: "Utiliser `json.loads()`, `msgpack` ou un schéma typé (`pydantic`).",
    },
    DirectSastRule {
        pattern: "pickle.load(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation non sécurisée",
        message: "`pickle.load()` permet l'exécution de code arbitraire (RCE)",
        remediation: "Utiliser `json.load()` ou `safetensors` pour les modèles ML.",
    },
    DirectSastRule {
        pattern: "cPickle.loads(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation non sécurisée",
        message: "`cPickle.loads()` expose à une RCE immédiate",
        remediation: "Remplacer par `json.loads()`.",
    },
    DirectSastRule {
        pattern: "_pickle.loads(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation non sécurisée",
        message: "`_pickle.loads()` expose à une RCE immédiate",
        remediation: "Remplacer par `json.loads()`.",
    },
    DirectSastRule {
        pattern: "dill.loads(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation non sécurisée",
        message: "`dill.loads()` permet l'exécution de code Python arbitraire",
        remediation: "Utiliser un format de sérialisation sûr (`json`).",
    },
    DirectSastRule {
        pattern: "marshal.loads(",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-502",
        category: "Désérialisation non sécurisée",
        message: "`marshal.loads()` n'est pas conçu pour des données non fiables (risque RCE/crash)",
        remediation: "Utiliser `json.loads()`.",
    },
    DirectSastRule {
        pattern: "shelve.open(",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-502",
        category: "Désérialisation non sécurisée",
        message: "`shelve.open()` utilise `pickle` en interne et expose à une RCE",
        remediation: "Utiliser `sqlite3` ou un stockage JSON.",
    },
    DirectSastRule {
        pattern: "yaml.load(",
        guard_absent: Some("Loader"),
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation YAML non sécurisée",
        message: "`yaml.load()` sans `SafeLoader` permet l'instanciation d'objets Python arbitraires",
        remediation: "Utiliser `yaml.safe_load()` ou `yaml.load(data, Loader=yaml.SafeLoader)`.",
    },
    DirectSastRule {
        pattern: "yaml.unsafe_load(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation YAML non sécurisée",
        message: "`yaml.unsafe_load()` permet une exécution de code arbitraire (RCE)",
        remediation: "Utiliser `yaml.safe_load()`.",
    },
    DirectSastRule {
        pattern: "jsonpickle.decode(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation non sécurisée",
        message: "`jsonpickle.decode()` instancie des classes arbitraires (RCE)",
        remediation: "Utiliser `json.loads()`.",
    },
    DirectSastRule {
        pattern: "torch.load(",
        guard_absent: Some("weights_only=True"),
        severity: ReviewSeverity::High,
        cwe: "CWE-502",
        category: "Désérialisation ML non sécurisée",
        message: "`torch.load()` sans `weights_only=True` utilise `pickle` et permet une RCE via un checkpoint piégé",
        remediation: "Passer `weights_only=True` ou utiliser `safetensors`.",
    },
    DirectSastRule {
        pattern: "allow_pickle=True",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-502",
        category: "Désérialisation NumPy non sécurisée",
        message: "`numpy.load(..., allow_pickle=True)` permet l'exécution de code arbitraire",
        remediation: "Définir `allow_pickle=False`.",
    },
    DirectSastRule {
        pattern: "unserialize($_",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "PHP Object Injection",
        message: "`unserialize()` sur une entrée utilisateur (`$_GET`/`$_POST`) permet une PHP Object Injection / RCE",
        remediation: "Utiliser `json_decode()` ou `allowed_classes => false`.",
    },
    DirectSastRule {
        pattern: "ObjectInputStream(",
        guard_absent: Some("ObjectInputFilter"),
        severity: ReviewSeverity::High,
        cwe: "CWE-502",
        category: "Désérialisation Java non sécurisée",
        message: "`ObjectInputStream` sans filtre de classes expose aux gadget chains RCE",
        remediation: "Configurer un `ObjectInputFilter` strict ou utiliser Jackson/JSON.",
    },
    DirectSastRule {
        pattern: "XMLDecoder(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation XML Java (RCE)",
        message: "`java.beans.XMLDecoder` exécute des méthodes Java arbitraires lors du parsing",
        remediation: "Ne jamais utiliser `XMLDecoder` sur des flux externes.",
    },
    DirectSastRule {
        pattern: "BinaryFormatter",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation .NET non sécurisée",
        message: "`BinaryFormatter` est intrinsèquement vulnérable aux attaques RCE",
        remediation: "Utiliser `System.Text.Json` ou `Protobuf`.",
    },
    DirectSastRule {
        pattern: "TypeNameHandling.All",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation JSON.NET non sécurisée",
        message: "`TypeNameHandling.All` dans Newtonsoft.Json permet l'instanciation de gadgets RCE",
        remediation: "Utiliser `TypeNameHandling.None`.",
    },
    DirectSastRule {
        pattern: "TypeNameHandling.Auto",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-502",
        category: "Désérialisation JSON.NET non sécurisée",
        message: "`TypeNameHandling.Auto` expose aux attaques de désérialisation .NET",
        remediation: "Utiliser `TypeNameHandling.None` ou un `ISerializationBinder` whitelisté.",
    },
    DirectSastRule {
        pattern: "Marshal.load(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-502",
        category: "Désérialisation Ruby non sécurisée",
        message: "`Marshal.load` exécute du code arbitraire sur une charge utile non fiable",
        remediation: "Utiliser `JSON.parse`.",
    },

    // --- CWE-327 / CWE-328: Weak Cryptography & ECB Mode ---
    DirectSastRule {
        pattern: "AES.MODE_ECB",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Cryptographie faible (Mode ECB)",
        message: "Le mode de chiffrement `AES.MODE_ECB` est déterministe et révèle les motifs des données",
        remediation: "Utiliser `AES-GCM` (`MODE_GCM`) ou `ChaCha20-Poly1305`.",
    },
    DirectSastRule {
        pattern: "modes.ECB(",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Cryptographie faible (Mode ECB)",
        message: "`modes.ECB()` ne fournit pas de sécurité sémantique (fuite de motifs)",
        remediation: "Utiliser `AESGCM` ou `ChaCha20Poly1305`.",
    },
    DirectSastRule {
        pattern: "Cipher.getInstance(\"AES/ECB",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Cryptographie faible (Mode ECB)",
        message: "`AES/ECB` en Java chiffrement sans vecteur d'initialisation ni authentification",
        remediation: "Utiliser `AES/GCM/NoPadding`.",
    },
    DirectSastRule {
        pattern: "Cipher.getInstance(\"DES",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Algorithme cryptographique obsolète (DES/3DES)",
        message: "L'algorithme `DES`/`3DES` est cassé ou obsolète (clé de 56 bits / Sweet32)",
        remediation: "Utiliser `AES-256-GCM`.",
    },
    DirectSastRule {
        pattern: "Cipher.getInstance(\"RC4",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Algorithme cryptographique cassé (RC4)",
        message: "Le chiffrement de flux `RC4` présente des biais statistiques critiques",
        remediation: "Utiliser `AES-GCM` ou `ChaCha20-Poly1305`.",
    },
    DirectSastRule {
        pattern: "createCipheriv('aes-128-ecb'",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Cryptographie faible (AES-ECB)",
        message: "Utilisation du mode `aes-128-ecb` non sécurisé dans Node.js `crypto`",
        remediation: "Utiliser `aes-256-gcm`.",
    },
    DirectSastRule {
        pattern: "createCipheriv(\"aes-128-ecb\"",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Cryptographie faible (AES-ECB)",
        message: "Utilisation du mode `aes-128-ecb` non sécurisé dans Node.js `crypto`",
        remediation: "Utiliser `aes-256-gcm`.",
    },
    DirectSastRule {
        pattern: "createCipheriv('aes-256-ecb'",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Cryptographie faible (AES-ECB)",
        message: "Utilisation du mode `aes-256-ecb` non sécurisé dans Node.js `crypto`",
        remediation: "Utiliser `aes-256-gcm`.",
    },
    DirectSastRule {
        pattern: "createCipheriv(\"aes-256-ecb\"",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Cryptographie faible (AES-ECB)",
        message: "Utilisation du mode `aes-256-ecb` non sécurisé dans Node.js `crypto`",
        remediation: "Utiliser `aes-256-gcm`.",
    },
    DirectSastRule {
        pattern: "crypto.createCipher(",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Dérivation de clé faible sans IV (`createCipher`)",
        message: "`crypto.createCipher()` dérive une clé MD5 sans sel et sans IV",
        remediation: "Utiliser `crypto.createCipheriv()` avec `scrypt`/`argon2` et un IV aléatoire.",
    },
    DirectSastRule {
        pattern: "des.NewCipher(",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Algorithme cryptographique cassé (DES)",
        message: "`crypto/des.NewCipher` utilise DES (56 bits), cassable par force brute",
        remediation: "Utiliser `crypto/aes` avec `cipher.NewGCM`.",
    },
    DirectSastRule {
        pattern: "rc4.NewCipher(",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-327",
        category: "Algorithme cryptographique cassé (RC4)",
        message: "`crypto/rc4.NewCipher` est cryptographiquement cassé",
        remediation: "Utiliser `chacha20poly1305` ou `aes-gcm`.",
    },
    DirectSastRule {
        pattern: "md5($password",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-916",
        category: "Hachage de mot de passe faible (MD5)",
        message: "Hachage de mot de passe avec `md5()` vulnérable aux tables arc-en-ciel et GPU",
        remediation: "Utiliser `password_hash($password, PASSWORD_ARGON2ID)`.",
    },
    DirectSastRule {
        pattern: "sha1($password",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-916",
        category: "Hachage de mot de passe faible (SHA-1)",
        message: "Hachage de mot de passe avec `sha1()` sans dérivation lente ni sel",
        remediation: "Utiliser `Argon2id`, `bcrypt` ou `scrypt`.",
    },

    // --- CWE-295: Disabled TLS / SSL Certificate Verification ---
    DirectSastRule {
        pattern: "NODE_TLS_REJECT_UNAUTHORIZED = '0'",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-295",
        category: "Vérification TLS désactivée",
        message: "`NODE_TLS_REJECT_UNAUTHORIZED = '0'` désactive toute validation de certificat TLS (attaque MitM)",
        remediation: "Supprimer ce flag et configurer le CA racine via `NODE_EXTRA_CA_CERTS`.",
    },
    DirectSastRule {
        pattern: "NODE_TLS_REJECT_UNAUTHORIZED = \"0\"",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-295",
        category: "Vérification TLS désactivée",
        message: "`NODE_TLS_REJECT_UNAUTHORIZED = \"0\"` désactive la validation TLS sur tout le processus Node",
        remediation: "Valider les certificats TLS avec une autorité de certification reconnue.",
    },
    DirectSastRule {
        pattern: "NODE_TLS_REJECT_UNAUTHORIZED=0",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-295",
        category: "Vérification TLS désactivée",
        message: "`NODE_TLS_REJECT_UNAUTHORIZED=0` expose les connexions HTTPS aux interceptions MitM",
        remediation: "Retirer `NODE_TLS_REJECT_UNAUTHORIZED=0`.",
    },
    DirectSastRule {
        pattern: "rejectUnauthorized: false",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-295",
        category: "Vérification de certificat TLS désactivée",
        message: "`rejectUnauthorized: false` accepte les certificats auto-signés ou falsifiés (MitM)",
        remediation: "Activer `rejectUnauthorized: true` et fournir `ca` si nécessaire.",
    },
    DirectSastRule {
        pattern: "verify=False",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-295",
        category: "Vérification TLS Python désactivée",
        message: "`verify=False` dans `requests`/`httpx` désactive la vérification du certificat HTTPS",
        remediation: "Utiliser `verify=True` ou fournir le chemin du bundle CA.",
    },
    DirectSastRule {
        pattern: "_create_unverified_context",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-295",
        category: "Contexte SSL non vérifié",
        message: "`ssl._create_unverified_context` désactive la validation des certificats TLS",
        remediation: "Utiliser `ssl.create_default_context()`.",
    },
    DirectSastRule {
        pattern: "InsecureSkipVerify: true",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-295",
        category: "Vérification TLS Go désactivée",
        message: "`InsecureSkipVerify: true` rend le client TLS Go vulnérable aux attaques Man-in-the-Middle",
        remediation: "Retirer `InsecureSkipVerify: true` et configurer `RootCAs`.",
    },
    DirectSastRule {
        pattern: "danger_accept_invalid_certs(true)",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-295",
        category: "Vérification TLS Rust/Reqwest désactivée",
        message: "`danger_accept_invalid_certs(true)` accepte n'importe quel certificat TLS invalide ou usurpé",
        remediation: "Supprimer `danger_accept_invalid_certs(true)` et utiliser `add_root_certificate`.",
    },
    DirectSastRule {
        pattern: "danger_accept_invalid_hostnames(true)",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-295",
        category: "Vérification de nom d'hôte TLS désactivée",
        message: "`danger_accept_invalid_hostnames(true)` permet l'usurpation d'hôte TLS",
        remediation: "Supprimer `danger_accept_invalid_hostnames(true)`.",
    },
    DirectSastRule {
        pattern: "CURLOPT_SSL_VERIFYPEER, false",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-295",
        category: "Vérification cURL SSL désactivée",
        message: "`CURLOPT_SSL_VERIFYPEER, false` désactive la validation du certificat serveur",
        remediation: "Maintenir `CURLOPT_SSL_VERIFYPEER` à `true`.",
    },

    // --- CWE-347 / CWE-287: JWT Verification Bypass ---
    DirectSastRule {
        pattern: "algorithms=[\"none\"]",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-347",
        category: "Contournement de signature JWT (`alg: none`)",
        message: "Accepter l'algorithme JWT `none` permet à un attaquant de forger des jetons arbitraires sans clé",
        remediation: "Spécifier explicitement un algorithme asymétrique ou HMAC fort (`RS256`, `EdDSA`, `HS256`).",
    },
    DirectSastRule {
        pattern: "algorithms=['none']",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-347",
        category: "Contournement de signature JWT (`alg: none`)",
        message: "Accepter l'algorithme JWT `none` permet la falsification totale des jetons d'authentification",
        remediation: "Interdire `none` et imposer `RS256` / `EdDSA`.",
    },
    DirectSastRule {
        pattern: "\"verify_signature\": False",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-347",
        category: "Signature JWT non vérifiée",
        message: "`\"verify_signature\": False` désactive la vérification cryptographique du jeton JWT",
        remediation: "Toujours vérifier la signature JWT avec la clé publique ou secrète.",
    },
    DirectSastRule {
        pattern: "'verify_signature': False",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-347",
        category: "Signature JWT non vérifiée",
        message: "`'verify_signature': False` permet l'injection de claims JWT falsifiés",
        remediation: "Activer `verify_signature: True`.",
    },

    // --- CWE-611: XML External Entity (XXE) Injection ---
    DirectSastRule {
        pattern: "resolve_entities=True",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-611",
        category: "Injection d'entités externes XML (XXE)",
        message: "`resolve_entities=True` dans `lxml` permet la lecture de fichiers locaux et SSRF via XXE",
        remediation: "Passer `resolve_entities=False, no_network=True` ou utiliser `defusedxml`.",
    },
    DirectSastRule {
        pattern: "LIBXML_NOENT",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-611",
        category: "Injection d'entités externes XML (XXE)",
        message: "`LIBXML_NOENT` active la substitution d'entités XML externes (risque XXE)",
        remediation: "Supprimer `LIBXML_NOENT` lors du parsing XML.",
    },
    DirectSastRule {
        pattern: "disallow-doctype-decl\", false",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-611",
        category: "Injection XXE Java",
        message: "Autoriser `DOCTYPE` dans le parseur XML Java expose aux attaques XXE et Billion Laughs",
        remediation: "Activer `http://apache.org/xml/features/disallow-doctype-decl` à `true`.",
    },

    // --- CWE-1321 / CWE-915: Prototype Pollution & Mass Assignment ---
    DirectSastRule {
        pattern: "[\"__proto__\"]",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-1321",
        category: "Pollution de prototype JavaScript",
        message: "Accès ou mutation directe de `[\"__proto__\"]` exposant à une Prototype Pollution",
        remediation: "Utiliser `Object.create(null)`, `Map`, ou filtrer `__proto__`, `constructor`, `prototype`.",
    },
    DirectSastRule {
        pattern: ".__proto__ =",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-1321",
        category: "Pollution de prototype JavaScript",
        message: "Mutation directe de `.__proto__` pouvant altérer le prototype global `Object.prototype`",
        remediation: "Éviter toute mutation de `__proto__`.",
    },
    DirectSastRule {
        pattern: "params.permit!",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-915",
        category: "Mass Assignment (Rails `permit!`)",
        message: "`params.permit!` autorise tous les attributs utilisateur sans filtrage (élévation de privilèges)",
        remediation: "Lister explicitement les champs autorisés dans `params.require(...).permit(...)`.",
    },

    // --- CWE-942 / CWE-352: CORS & CSRF Misconfigurations ---
    DirectSastRule {
        pattern: "@csrf_exempt",
        guard_absent: None,
        severity: ReviewSeverity::Medium,
        cwe: "CWE-352",
        category: "Protection CSRF désactivée",
        message: "`@csrf_exempt` désactive la vérification du jeton anti-CSRF sur cet endpoint",
        remediation: "Maintenir la protection CSRF ou exiger une authentification Bearer hors cookie.",
    },

    // --- CWE-119 / CWE-120 / CWE-676: Memory Safety Hazards (C/C++ & Unsafe Rust) ---
    DirectSastRule {
        pattern: "gets(",
        guard_absent: Some("fgets("),
        severity: ReviewSeverity::Critical,
        cwe: "CWE-120",
        category: "Débordement de tampon C (`gets`)",
        message: "`gets()` ne vérifie aucune limite de taille et provoque un Buffer Overflow immédiat",
        remediation: "Utiliser `fgets(buf, sizeof(buf), stdin)`.",
    },
    DirectSastRule {
        pattern: "strcpy(",
        guard_absent: Some("strncpy("),
        severity: ReviewSeverity::High,
        cwe: "CWE-120",
        category: "Fonction C non bornée (`strcpy`)",
        message: "`strcpy()` copie sans vérification de taille de destination (Buffer Overflow)",
        remediation: "Utiliser `snprintf()` ou `strlcpy()`.",
    },
    DirectSastRule {
        pattern: "strcat(",
        guard_absent: Some("strncat("),
        severity: ReviewSeverity::High,
        cwe: "CWE-120",
        category: "Fonction C non bornée (`strcat`)",
        message: "`strcat()` concatène sans vérifier la capacité du buffer cible",
        remediation: "Utiliser `snprintf()` ou `strlcat()`.",
    },
    DirectSastRule {
        pattern: "sprintf(",
        guard_absent: Some("snprintf("),
        severity: ReviewSeverity::High,
        cwe: "CWE-120",
        category: "Formatage C non borné (`sprintf`)",
        message: "`sprintf()` écrit dans un tampon sans limite de taille (Buffer Overflow)",
        remediation: "Utiliser `snprintf(buf, sizeof(buf), ...)`.",
    },
    DirectSastRule {
        pattern: "std::mem::transmute",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-704",
        category: "Rust Unsafe (`mem::transmute`)",
        message: "`std::mem::transmute` contourne le système de types Rust et peut causer un Undefined Behavior (UB)",
        remediation: "Préférer `TryFrom`, `bytemuck`, `zerocopy` ou des conversions de pointeurs explicites.",
    },
    DirectSastRule {
        pattern: "core::mem::transmute",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-704",
        category: "Rust Unsafe (`mem::transmute`)",
        message: "`core::mem::transmute` contourne la sécurité mémoire du compilateur Rust",
        remediation: "Remplacer par une conversion sûre ou `bytemuck`.",
    },
    DirectSastRule {
        pattern: "std::mem::uninitialized()",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-908",
        category: "Rust Unsafe (`mem::uninitialized`)",
        message: "`std::mem::uninitialized()` provoque un Undefined Behavior immédiat pour la plupart des types Rust",
        remediation: "Utiliser `std::mem::MaybeUninit`.",
    },
    DirectSastRule {
        pattern: "static mut ",
        guard_absent: None,
        severity: ReviewSeverity::Medium,
        cwe: "CWE-362",
        category: "État global mutable non synchronisé (`static mut`)",
        message: "`static mut` en Rust est sujet aux data races et à l'aliasing mutable indéfini",
        remediation: "Utiliser `OnceLock`, `Mutex`, `RwLock` ou des types `Atomic*`.",
    },

    // --- CWE-829 / CWE-250: CI/CD GitHub Actions Injection & Container Security ---
    DirectSastRule {
        pattern: "${{ github.event.issue.title }}",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-78",
        category: "GitHub Actions Expression Injection",
        message: "Interpolation directe de `${{ github.event.issue.title }}` permettant l'injection de commandes dans le runner CI",
        remediation: "Passer la valeur via une variable d'environnement `env:` et la référencer avec `\"$ISSUE_TITLE\"`.",
    },
    DirectSastRule {
        pattern: "${{ github.event.issue.body }}",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-78",
        category: "GitHub Actions Expression Injection",
        message: "Interpolation directe de `${{ github.event.issue.body }}` permettant une RCE sur le runner GitHub Actions",
        remediation: "Passer la valeur via `env:` au lieu de l'interpoler avec `${{ ... }}`.",
    },
    DirectSastRule {
        pattern: "${{ github.event.pull_request.title }}",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-78",
        category: "GitHub Actions Expression Injection (Pwn Request)",
        message: "Interpolation directe de `${{ github.event.pull_request.title }}` exposant le workflow CI à une injection shell",
        remediation: "Définir une variable `env:` intermédiaire.",
    },
    DirectSastRule {
        pattern: "${{ github.event.pull_request.body }}",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-78",
        category: "GitHub Actions Expression Injection (Pwn Request)",
        message: "Interpolation directe de `${{ github.event.pull_request.body }}` permettant l'exfiltration de `GITHUB_TOKEN`/secrets",
        remediation: "Définir une variable `env:` intermédiaire.",
    },
    DirectSastRule {
        pattern: "${{ github.event.comment.body }}",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-78",
        category: "GitHub Actions Expression Injection",
        message: "Interpolation directe de `${{ github.event.comment.body }}` permettant à tout commentateur d'exécuter du code dans la CI",
        remediation: "Passer le commentaire via `env:`.",
    },
    DirectSastRule {
        pattern: "${{ github.head_ref }}",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-78",
        category: "GitHub Actions Branch Name Injection",
        message: "`${{ github.head_ref }}` est contrôlé par l'auteur d'un fork et peut contenir des métacaractères shell",
        remediation: "Passer `github.head_ref` via une variable `env:`.",
    },
    DirectSastRule {
        pattern: "privileged: true",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-250",
        category: "Conteneur Docker/Kubernetes privilégié",
        message: "`privileged: true` accorde au conteneur un accès root complet aux périphériques de l'hôte (évasion de conteneur)",
        remediation: "Définir `privileged: false` et accorder uniquement les capabilities Linux minimales.",
    },
    DirectSastRule {
        pattern: "chmod 777 ",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-732",
        category: "Permissions de fichiers excessives (`chmod 777`)",
        message: "`chmod 777` rend la cible accessible en écriture et exécution à tous les utilisateurs locaux",
        remediation: "Utiliser le moindre privilège (`chmod 750`, `chmod 640` ou `chmod 600`).",
    },
    DirectSastRule {
        pattern: "chmod -R 777 ",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-732",
        category: "Permissions récursives excessives (`chmod -R 777`)",
        message: "`chmod -R 777` expose récursivement toute l'arborescence en écriture universelle",
        remediation: "Restreindre les permissions à `750`/`640`.",
    },

    // --- Electron / Tauri / WebView / Mobile Security ---
    DirectSastRule {
        pattern: "nodeIntegration: true",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-749",
        category: "Sécurité Electron (`nodeIntegration: true`)",
        message: "`nodeIntegration: true` transforme toute faille XSS dans le renderer en exécution de code arbitraire (RCE)",
        remediation: "Définir `nodeIntegration: false` et `contextIsolation: true` avec un script `preload` limité.",
    },
    DirectSastRule {
        pattern: "contextIsolation: false",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-749",
        category: "Sécurité Electron (`contextIsolation: false`)",
        message: "`contextIsolation: false` permet à la page web de modifier le contexte global du script preload et d'IPC",
        remediation: "Activer `contextIsolation: true` et utiliser `contextBridge.exposeInMainWorld`.",
    },
    DirectSastRule {
        pattern: "webSecurity: false",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-346",
        category: "Sécurité WebView (`webSecurity: false`)",
        message: "`webSecurity: false` désactive la Same-Origin Policy dans Electron/WebView",
        remediation: "Maintenir `webSecurity: true`.",
    },
    DirectSastRule {
        pattern: "setAllowUniversalAccessFromFileURLs(true)",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-200",
        category: "Sécurité WebView Android",
        message: "`setAllowUniversalAccessFromFileURLs(true)` permet à un fichier local de lire n'importe quelle origine",
        remediation: "Définir `setAllowUniversalAccessFromFileURLs(false)`.",
    },

    // --- OWASP LLM Top 10 (2025) ---
    DirectSastRule {
        pattern: "trust_remote_code=True",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "OWASP-LLM05",
        category: "Supply Chain IA (`trust_remote_code=True`)",
        message: "`trust_remote_code=True` exécute automatiquement du code Python distant depuis le dépôt HuggingFace",
        remediation: "Épingler un commit vérifié (`revision=`) ou désactiver `trust_remote_code=False`.",
    },
    DirectSastRule {
        pattern: "allow_dangerous_deserialization=True",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "OWASP-LLM05",
        category: "Désérialisation IA dangereuse (LangChain/FAISS)",
        message: "`allow_dangerous_deserialization=True` autorise le chargement de fichiers pickle non fiables (RCE)",
        remediation: "Ne jamais charger d'index vectoriel externe avec `allow_dangerous_deserialization=True`.",
    },
    DirectSastRule {
        pattern: "allow_dangerous_code=True",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "OWASP-LLM08",
        category: "Excessive Agency IA (`allow_dangerous_code=True`)",
        message: "`allow_dangerous_code=True` permet au LLM d'exécuter du code Python arbitraire sans bac à sable",
        remediation: "Exécuter les outils de code dans un conteneur isolé sans réseau ou désactiver ce flag.",
    },
    DirectSastRule {
        pattern: "PythonREPLTool(",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "OWASP-LLM08",
        category: "Excessive Agency IA (`PythonREPLTool`)",
        message: "`PythonREPLTool` expose l'interpréteur Python hôte aux prompts du modèle (risque RCE par Prompt Injection)",
        remediation: "Isoler l'exécution dans un bac à sable éphémère.",
    },

    // --- NoSQL, JNDI/Log4Shell, LDAP & Cypher Injection ---
    DirectSastRule {
        pattern: "$where:",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-943",
        category: "Injection NoSQL MongoDB (`$where`)",
        message: "L'opérateur MongoDB `$where` évalue du JavaScript côté serveur et expose aux injections NoSQL",
        remediation: "Utiliser des opérateurs de requête déclaratifs (`$eq`, `$in`) et désactiver le moteur JS de MongoDB.",
    },
    DirectSastRule {
        pattern: "\"$where\":",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-943",
        category: "Injection NoSQL MongoDB (`$where`)",
        message: "L'opérateur MongoDB `\"$where\"` permet l'exécution de JavaScript arbitraire dans la base",
        remediation: "Remplacer `$where` par des filtres standards.",
    },
    DirectSastRule {
        pattern: "InitialContext().lookup(",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-917",
        category: "Injection JNDI / RCE (Log4Shell-style)",
        message: "`InitialContext().lookup()` sur une URI externe permet le chargement de classes distantes (RCE)",
        remediation: "Restreindre les schémas JNDI autorisés et ne jamais passer d'entrée utilisateur à `lookup()`.",
    },
    DirectSastRule {
        pattern: "ctx.lookup(req.",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-917",
        category: "Injection JNDI (RCE)",
        message: "Appel `lookup()` JNDI directement alimenté par une requête utilisateur",
        remediation: "Interdire toute résolution JNDI dynamique depuis des paramètres HTTP.",
    },

    // --- Cloud IaC, Kubernetes, Docker & Framework Misconfigurations ---
    DirectSastRule {
        pattern: "hostPID: true",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-250",
        category: "Sécurité Kubernetes (`hostPID: true`)",
        message: "`hostPID: true` partage l'espace de processus de l'hôte avec le pod Kubernetes",
        remediation: "Définir `hostPID: false`.",
    },
    DirectSastRule {
        pattern: "hostNetwork: true",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-250",
        category: "Sécurité Kubernetes (`hostNetwork: true`)",
        message: "`hostNetwork: true` expose la pile réseau de l'hôte Kubernetes au pod",
        remediation: "Définir `hostNetwork: false`.",
    },
    DirectSastRule {
        pattern: "allowPrivilegeEscalation: true",
        guard_absent: None,
        severity: ReviewSeverity::Medium,
        cwe: "CWE-250",
        category: "Sécurité Kubernetes (`allowPrivilegeEscalation`)",
        message: "`allowPrivilegeEscalation: true` autorise les binaires setuid/setgid dans le conteneur",
        remediation: "Définir `allowPrivilegeEscalation: false` dans `securityContext`.",
    },
    DirectSastRule {
        pattern: "acl = \"public-read-write\"",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-732",
        category: "Bucket Cloud S3 public en écriture (`public-read-write`)",
        message: "Un bucket S3 configuré avec `acl = \"public-read-write\"` est modifiable par tout Internet",
        remediation: "Utiliser `acl = \"private\"` et activer `aws_s3_bucket_public_access_block`.",
    },
    DirectSastRule {
        pattern: "dangerousRemoteDomainIpcAccess",
        guard_absent: None,
        severity: ReviewSeverity::Critical,
        cwe: "CWE-749",
        category: "Sécurité Tauri (`dangerousRemoteDomainIpcAccess`)",
        message: "`dangerousRemoteDomainIpcAccess` expose les commandes IPC natives Tauri à un domaine distant",
        remediation: "Ne pas exposer le pont IPC Tauri à des origines web distantes.",
    },
    DirectSastRule {
        pattern: "dangerouslyAllowSVG: true",
        guard_absent: Some("contentSecurityPolicy"),
        severity: ReviewSeverity::Medium,
        cwe: "CWE-79",
        category: "Sécurité Next.js (`dangerouslyAllowSVG`)",
        message: "`dangerouslyAllowSVG: true` sans `contentSecurityPolicy` restrictive expose aux XSS via fichiers SVG",
        remediation: "Ajouter `contentSecurityPolicy: \"default-src 'self'; script-src 'none'; sandbox;\"`.",
    },
    DirectSastRule {
        pattern: "slice::from_raw_parts(",
        guard_absent: None,
        severity: ReviewSeverity::Medium,
        cwe: "CWE-119",
        category: "Rust Unsafe (`slice::from_raw_parts`)",
        message: "`slice::from_raw_parts` exige que le pointeur soit non-nul, aligné et valide sur toute la longueur",
        remediation: "Vérifier l'alignement, la non-nullité et les bornes avant l'appel.",
    },
    DirectSastRule {
        pattern: "slice::from_raw_parts_mut(",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-119",
        category: "Rust Unsafe (`slice::from_raw_parts_mut`)",
        message: "`slice::from_raw_parts_mut` exige l'exclusivité d'aliasing, l'alignement et la validité mémoire",
        remediation: "Vérifier les invariants d'aliasing et de bornes ou utiliser une abstraction sûre.",
    },
    DirectSastRule {
        pattern: ".unwrap_unchecked()",
        guard_absent: None,
        severity: ReviewSeverity::High,
        cwe: "CWE-754",
        category: "Rust Unsafe (`unwrap_unchecked`)",
        message: "`.unwrap_unchecked()` provoque un Undefined Behavior immédiat si la valeur est `None` ou `Err`",
        remediation: "Utiliser `.unwrap()` ou `.expect()` ou gérer le cas d'erreur.",
    },
];

/// Returns the total number of concrete vulnerability & secret signatures covered by the engine.
pub fn total_signature_coverage_count() -> usize {
    let secret_prefixes = SECRET_PREFIX_RULES.len();
    let private_keys = PRIVATE_KEY_HEADERS.len();
    let cred_uris = CREDENTIAL_URI_SCHEMES.len() * CREDENTIAL_URI_CONTEXTS.len();
    let generic_secrets =
        GENERIC_SECRET_ASSIGNMENT_KEYS.len() * SECRET_ASSIGNMENT_OPERATORS.len();
    let sqli_matrix =
        SQL_QUERY_SINKS.len() * SQL_VERBS.len() * SQL_INTERPOLATION_MARKERS.len();
    let cmdi_matrix = COMMAND_SINKS.len() * COMMAND_INTERPOLATION_VECTORS.len();
    let xss_matrix = XSS_SINKS.len() * XSS_SOURCES_AND_INTERPOLATIONS.len();
    let code_exec_matrix = CODE_EXEC_SINKS.len() * CODE_EXEC_VECTORS.len();
    let path_traversal_matrix = FILE_SINKS.len() * UNTRUSTED_PATH_SOURCES.len();
    let ssrf_matrix = HTTP_CLIENT_SINKS.len() * SSRF_TARGETS_AND_SOURCES.len();
    let prng_matrix = WEAK_PRNG_SINKS.len() * SECURITY_SENSITIVE_CONTEXT_TOKENS.len();
    let direct_sast = DIRECT_SAST_SIGNATURES.len();

    secret_prefixes
        + private_keys
        + cred_uris
        + generic_secrets
        + sqli_matrix
        + cmdi_matrix
        + xss_matrix
        + code_exec_matrix
        + path_traversal_matrix
        + ssrf_matrix
        + prng_matrix
        + direct_sast
}

fn is_comment_line(trimmed: &str) -> bool {
    trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with("<!--")
        || trimmed.starts_with("--")
}

fn is_placeholder_secret(val: &str) -> bool {
    let lower = val.to_ascii_lowercase();
    lower.is_empty()
        || lower.len() < 12
        || lower.contains("your_")
        || lower.contains("your-")
        || lower.contains("example")
        || lower.contains("placeholder")
        || lower.contains("changeme")
        || lower.contains("replace_")
        || lower.contains("todo")
        || lower.contains("xxxx")
        || lower.contains("****")
        || lower.contains("000000")
        || matches!(lower.as_str(), "123456" | "12345678" | "1234567890")
        || lower.contains("dummy")
        || lower.contains("test")
        || lower.contains("mock")
        || lower.contains("sample")
        || lower.contains("localhost")
        || lower.contains("127.0.0.1")
        || lower.starts_with('$')
        || lower.starts_with("env.")
        || lower.starts_with("process.env")
        || lower.starts_with("os.environ")
        || lower.starts_with("std::env")
}

fn push_unique_finding(
    findings: &mut Vec<ReviewFinding>,
    seen: &mut HashSet<(usize, &'static str)>,
    finding: ReviewFinding,
) {
    if seen.insert((finding.line, finding.cwe)) {
        findings.push(finding);
    }
}

/// Core SAST & Secret scanner operating on raw file content.
pub fn scan_content_for_review(raw_path: &str, content: &str) -> Vec<ReviewFinding> {
    let mut findings = Vec::new();
    let mut seen: HashSet<(usize, &'static str)> = HashSet::new();

    let norm_path = raw_path.replace('\\', "/");
    let lower_path = norm_path.to_ascii_lowercase();
    let ext = Path::new(&norm_path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if matches!(ext.as_str(), "md" | "txt" | "lock" | "svg" | "png" | "jpg" | "ico") {
        return findings;
    }

    // Avoid self-flagging signature tables inside test/spec files or the scanner definition itself
    let is_test_or_scanner = lower_path.contains("test")
        || lower_path.contains("spec")
        || lower_path.contains("fixture")
        || lower_path.ends_with("code_review.rs");

    for (idx, line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // 1. Check Private Key / PEM Headers (even in comments or strings, unless test/scanner)
        if !is_test_or_scanner {
            for (header, desc) in PRIVATE_KEY_HEADERS {
                if trimmed.contains(header) {
                    push_unique_finding(
                        &mut findings,
                        &mut seen,
                        ReviewFinding {
                            severity: ReviewSeverity::Critical,
                            cwe: "CWE-321",
                            category: "Clé cryptographique en dur",
                            line: line_no,
                            message: format!("{desc} détectée (`{header}`)"),
                            remediation: "Charger la clé privée depuis un gestionnaire de secrets, un fichier hors dépôt ou une variable d'environnement.",
                        },
                    );
                    break;
                }
            }
        }

        // 2. Check 195+ Secret & API Token Prefixes
        if !is_test_or_scanner {
            for tok in trimmed.split(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '='
                    )
            }) {
                if tok.len() < 16 {
                    continue;
                }
                for rule in SECRET_PREFIX_RULES {
                    if tok.starts_with(rule.prefix) && tok.len() >= rule.min_len {
                        // Extra validation for AWS 20-char uppercase alphanumeric IDs
                        if matches!(
                            rule.prefix,
                            "AKIA"
                                | "ASIA"
                                | "ABIA"
                                | "ACCA"
                                | "AGPA"
                                | "AIDA"
                                | "AIPA"
                                | "ANPA"
                                | "ANVA"
                                | "APKA"
                                | "AROA"
                                | "ASCA"
                        ) && (tok.len() != 20
                            || !tok
                                .chars()
                                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
                        {
                            continue;
                        }
                        if is_placeholder_secret(tok) {
                            continue;
                        }
                        let preview: String = tok.chars().take(10).collect();
                        push_unique_finding(
                            &mut findings,
                            &mut seen,
                            ReviewFinding {
                                severity: ReviewSeverity::Critical,
                                cwe: "CWE-798",
                                category: "Secret / Jeton API en dur",
                                line: line_no,
                                message: format!(
                                    "{} exposé en clair (`{}...`)",
                                    rule.provider,
                                    preview
                                ),
                                remediation: "Révoquer immédiatement ce jeton et le lire via `std::env::var` / `process.env` / `os.environ`.",
                            },
                        );
                        break;
                    }
                }
            }
        }

        if is_comment_line(trimmed) || is_test_or_scanner {
            continue;
        }

        let lower_line = trimmed.to_ascii_lowercase();

        // 3. Check Authenticated Database & Broker Connection URIs (`scheme://user:password@host`)
        for scheme in CREDENTIAL_URI_SCHEMES {
            if let Some(pos) = lower_line.find(scheme) {
                let after_scheme = &trimmed[pos + scheme.len()..];
                let uri_end = after_scheme
                    .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ')' | ';'))
                    .unwrap_or(after_scheme.len());
                let authority_and_path = &after_scheme[..uri_end];
                if let Some(at_pos) = authority_and_path.find('@') {
                    let userinfo = &authority_and_path[..at_pos];
                    let hostpart = &authority_and_path[at_pos + 1..];
                    if let Some(colon_pos) = userinfo.find(':') {
                        let pass = &userinfo[colon_pos + 1..];
                        if !pass.is_empty()
                            && !pass.contains('{')
                            && !pass.starts_with('$')
                            && !is_placeholder_secret(pass)
                            && !hostpart.starts_with("localhost")
                            && !hostpart.starts_with("127.0.0.1")
                        {
                            push_unique_finding(
                                &mut findings,
                                &mut seen,
                                ReviewFinding {
                                    severity: ReviewSeverity::Critical,
                                    cwe: "CWE-798",
                                    category: "Identifiants URI en dur",
                                    line: line_no,
                                    message: format!(
                                        "URI de connexion `{scheme}...` contenant un mot de passe en clair"
                                    ),
                                    remediation: "Injecter l'URI complète ou le mot de passe depuis une variable d'environnement (`DATABASE_URL`).",
                                },
                            );
                            break;
                        }
                    }
                }
            }
        }

        // 4. Check Generic High-Confidence Secret Assignments (`api_key = "live_..."`)
        for key in GENERIC_SECRET_ASSIGNMENT_KEYS {
            if lower_line.contains(key) {
                for op in SECRET_ASSIGNMENT_OPERATORS {
                    let pattern = format!("{key}{op}");
                    let pattern_spaced = format!("{key} {op}");
                    let matched_pos = lower_line
                        .find(&pattern)
                        .map(|p| p + pattern.len())
                        .or_else(|| {
                            lower_line
                                .find(&pattern_spaced)
                                .map(|p| p + pattern_spaced.len())
                        });
                    if let Some(val_start) = matched_pos {
                        let rest = &trimmed[val_start..];
                        let val_end = rest
                            .find(|c: char| matches!(c, '"' | '\'' | '`'))
                            .unwrap_or(0);
                        let candidate = &rest[..val_end];
                        if candidate.len() >= 16
                            && !candidate.contains(' ')
                            && !candidate.contains('{')
                            && !is_placeholder_secret(candidate)
                        {
                            push_unique_finding(
                                &mut findings,
                                &mut seen,
                                ReviewFinding {
                                    severity: ReviewSeverity::High,
                                    cwe: "CWE-798",
                                    category: "Secret codé en dur",
                                    line: line_no,
                                    message: format!(
                                        "Assignation statique suspecte sur `{key}` (valeur de {} caractères)",
                                        candidate.len()
                                    ),
                                    remediation: "Externaliser ce secret dans une variable d'environnement ou un coffre-fort de secrets.",
                                },
                            );
                            break;
                        }
                    }
                }
            }
        }

        // 5. Combinatorial SQL Injection Matrix (`CWE-89`)
        let has_sql_sink = SQL_QUERY_SINKS.iter().any(|s| trimmed.contains(s));
        let upper_line = trimmed.to_ascii_uppercase();
        let has_sql_verb = SQL_VERBS.iter().any(|v| upper_line.contains(v));
        let has_sql_interp = SQL_INTERPOLATION_MARKERS
            .iter()
            .any(|m| trimmed.contains(m));
        if (has_sql_sink && has_sql_interp && has_sql_verb)
            || (has_sql_verb
                && (trimmed.contains("format!(\"SELECT ")
                    || trimmed.contains("format!(\"INSERT ")
                    || trimmed.contains("format!(\"UPDATE ")
                    || trimmed.contains("format!(\"DELETE ")
                    || trimmed.contains("f\"SELECT ")
                    || trimmed.contains("f\"INSERT ")
                    || trimmed.contains("f\"UPDATE ")
                    || trimmed.contains("f\"DELETE ")
                    || trimmed.contains("`SELECT ") && trimmed.contains("${")
                    || trimmed.contains("`INSERT ") && trimmed.contains("${")
                    || trimmed.contains("`UPDATE ") && trimmed.contains("${")
                    || trimmed.contains("`DELETE ") && trimmed.contains("${")))
        {
            push_unique_finding(
                &mut findings,
                &mut seen,
                ReviewFinding {
                    severity: ReviewSeverity::Critical,
                    cwe: "CWE-89",
                    category: "Injection SQL (SQLi)",
                    line: line_no,
                    message: "Construction dynamique de requête SQL par interpolation ou concaténation de chaînes".to_string(),
                    remediation: "Utiliser exclusivement des requêtes préparées / paramétrées (`?`, `$1`, `:param`).",
                },
            );
        }

        // 6. Combinatorial OS Command & Shell Injection Matrix (`CWE-78`)
        if let Some(sink) = COMMAND_SINKS.iter().find(|s| trimmed.contains(**s)) {
            if let Some(vec_marker) = COMMAND_INTERPOLATION_VECTORS
                .iter()
                .find(|v| trimmed.contains(**v))
            {
                push_unique_finding(
                    &mut findings,
                    &mut seen,
                    ReviewFinding {
                        severity: ReviewSeverity::Critical,
                        cwe: "CWE-78",
                        category: "Injection de commandes OS",
                        line: line_no,
                        message: format!(
                            "Exécution de commande système via `{sink}` combinée avec un vecteur dynamique (`{vec_marker}`)"
                        ),
                        remediation: "Invoquer le binaire directement sans shell (`shell=False`) en passant un tableau d'arguments distincts.",
                    },
                );
            }
        }

        // 7. Combinatorial Cross-Site Scripting (XSS) Matrix (`CWE-79`)
        if let Some(sink) = XSS_SINKS.iter().find(|s| trimmed.contains(**s)) {
            if XSS_SOURCES_AND_INTERPOLATIONS
                .iter()
                .any(|src| trimmed.contains(src))
                || matches!(
                    *sink,
                    "dangerouslySetInnerHTML" | "v-html=" | "[innerHTML]=" | "{@html "
                )
            {
                push_unique_finding(
                    &mut findings,
                    &mut seen,
                    ReviewFinding {
                        severity: ReviewSeverity::High,
                        cwe: "CWE-79",
                        category: "Cross-Site Scripting (XSS)",
                        line: line_no,
                        message: format!(
                            "Injection HTML/DOM potentiellement non échappée via `{sink}`"
                        ),
                        remediation: "Utiliser `textContent`, l'échappement automatique du moteur de rendu, ou purifier avec `DOMPurify.sanitize()`.",
                    },
                );
            }
        }

        // 8. Combinatorial Code Injection, `eval`, & SSTI Matrix (`CWE-94` / `CWE-1336`)
        if let Some(sink) = CODE_EXEC_SINKS.iter().find(|s| trimmed.contains(**s)) {
            let is_direct_eval = matches!(
                *sink,
                "eval("
                    | "window.eval("
                    | "globalThis.eval("
                    | "new Function("
                    | "vm.runInNewContext("
                    | "Jinja2.from_string("
                    | "create_function("
            );
            if is_direct_eval || CODE_EXEC_VECTORS.iter().any(|v| trimmed.contains(v)) {
                push_unique_finding(
                    &mut findings,
                    &mut seen,
                    ReviewFinding {
                        severity: ReviewSeverity::Critical,
                        cwe: "CWE-94",
                        category: "Injection de code / SSTI",
                        line: line_no,
                        message: format!(
                            "Évaluation dynamique de code ou de template via `{sink}`"
                        ),
                        remediation: "Supprimer `eval`/`new Function`/`from_string` et utiliser un parseur de données déclaratif (`JSON.parse`) ou des templates précompilés.",
                    },
                );
            }
        }

        // 9. Combinatorial Path Traversal, LFI & ZipSlip Matrix (`CWE-22`)
        if let Some(sink) = FILE_SINKS.iter().find(|s| trimmed.contains(**s)) {
            if *sink == ".extractall(" && !trimmed.contains("filter=") {
                push_unique_finding(
                    &mut findings,
                    &mut seen,
                    ReviewFinding {
                        severity: ReviewSeverity::High,
                        cwe: "CWE-22",
                        category: "ZipSlip / TarSlip (Path Traversal d'archive)",
                        line: line_no,
                        message: "`.extractall()` sans paramètre `filter='data'` ou validation canonique des entrées d'archive".to_string(),
                        remediation: "Valider chaque chemin extrait avec `canonicalize()` / `os.path.realpath()` ou utiliser `filter='data'` (Python 3.12+).",
                    },
                );
            } else if let Some(src) = UNTRUSTED_PATH_SOURCES
                .iter()
                .find(|src| trimmed.contains(**src))
            {
                push_unique_finding(
                    &mut findings,
                    &mut seen,
                    ReviewFinding {
                        severity: ReviewSeverity::High,
                        cwe: "CWE-22",
                        category: "Path Traversal / LFI",
                        line: line_no,
                        message: format!(
                            "Accès fichier `{sink}` alimenté directement par une source non fiable (`{src}`)"
                        ),
                        remediation: "Canoniser le chemin (`canonicalize` / `realpath`) et vérifier qu'il commence bien par le répertoire racine autorisé.",
                    },
                );
            }
        }

        // 10. Combinatorial SSRF & Cloud Metadata Matrix (`CWE-918`)
        if let Some(sink) = HTTP_CLIENT_SINKS.iter().find(|s| trimmed.contains(**s)) {
            if let Some(target) = SSRF_TARGETS_AND_SOURCES
                .iter()
                .find(|t| trimmed.contains(**t))
            {
                push_unique_finding(
                    &mut findings,
                    &mut seen,
                    ReviewFinding {
                        severity: ReviewSeverity::High,
                        cwe: "CWE-918",
                        category: "Server-Side Request Forgery (SSRF)",
                        line: line_no,
                        message: format!(
                            "Requête réseau `{sink}` ciblant une source non validée ou un endpoint de métadonnées cloud (`{target}`)"
                        ),
                        remediation: "Valider l'hôte par liste blanche et bloquer les plages IP privées/link-local (`169.254.0.0/16`, `127.0.0.0/8`, `10.0.0.0/8`).",
                    },
                );
            }
        }

        // 11. Combinatorial Weak PRNG in Security Contexts (`CWE-338`)
        if let Some(prng) = WEAK_PRNG_SINKS.iter().find(|p| trimmed.contains(**p)) {
            if let Some(sec_tok) = SECURITY_SENSITIVE_CONTEXT_TOKENS
                .iter()
                .find(|t| lower_line.contains(**t))
            {
                push_unique_finding(
                    &mut findings,
                    &mut seen,
                    ReviewFinding {
                        severity: ReviewSeverity::High,
                        cwe: "CWE-338",
                        category: "PRNG cryptographiquement faible",
                        line: line_no,
                        message: format!(
                            "Générateur pseudo-aléatoire non cryptographique `{prng}` utilisé pour `{sec_tok}`"
                        ),
                        remediation: "Utiliser un CSPRNG (`crypto.randomBytes`, `crypto.getRandomValues`, `secrets.token_urlsafe`, `rand::rngs::OsRng`).",
                    },
                );
            }
        }

        // 12. Direct High-Precision SAST Rules (260+ Language & Framework Rules)
        for rule in DIRECT_SAST_SIGNATURES {
            if trimmed.contains(rule.pattern) {
                if let Some(guard) = rule.guard_absent {
                    if trimmed.contains(guard) {
                        continue;
                    }
                }
                push_unique_finding(
                    &mut findings,
                    &mut seen,
                    ReviewFinding {
                        severity: rule.severity,
                        cwe: rule.cwe,
                        category: rule.category,
                        line: line_no,
                        message: rule.message.to_string(),
                        remediation: rule.remediation,
                    },
                );
            }
        }
    }

    findings
}

/// Scans a file on disk for syntax/delimiter errors AND critical hardcoded secrets before `finish`.
pub fn scan_file_for_review(raw_path: &str, full_path: &Path) -> Vec<String> {
    let mut issues = Vec::new();
    let Ok(content) = fs::read_to_string(full_path) else {
        return issues;
    };

    // 1. Deterministic Syntax, Merge Conflict (`<<<<<<<`) & Delimiter Validation
    let syntax_tag = auto_validate_written_file(full_path, &content);
    if syntax_tag.contains("✗") || syntax_tag.contains("⚠️") {
        issues.push(format!("{raw_path}: {}", syntax_tag.trim()));
    }

    // 2. Only block `finish` on Critical hardcoded secrets/private keys (CWE-798 / CWE-321),
    // avoiding false-positive heuristic SAST rejections that forced redundant extra LLM turns.
    if content.len() <= 65_536 {
        for finding in scan_content_for_review(raw_path, &content) {
            if finding.severity == ReviewSeverity::Critical
                && matches!(finding.cwe, "CWE-798" | "CWE-321")
            {
                issues.push(finding.format_for_file(raw_path));
            }
        }
    }

    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_coverage_exceeds_5000_rules() {
        let total = total_signature_coverage_count();
        assert!(
            total >= 5000,
            "Expected at least 5,000 concrete vulnerability signatures, got {total}"
        );
    }

    #[test]
    fn detects_hardcoded_secrets_and_private_keys() {
        let code = r#"
const githubToken = "ghp_1234567890abcdefghijklmnopqrstuvwxyzABCD";
const openaiKey = "sk-proj-1234567890abcdefghijklmnopqrstuvwxyzABCDEF";
const dbUrl = "postgres://admin:SuperSecretProdPass99!@db.internal.corp:5432/prod";
const pem = "-----BEGIN OPENSSH PRIVATE KEY-----";
"#;
        let findings = scan_content_for_review("src/config.ts", code);
        assert!(findings.iter().any(|f| f.cwe == "CWE-798" && f.message.contains("GitHub")));
        assert!(findings.iter().any(|f| f.cwe == "CWE-798" && f.message.contains("OpenAI")));
        assert!(findings.iter().any(|f| f.cwe == "CWE-798" && f.message.contains("postgres://")));
        assert!(findings.iter().any(|f| f.cwe == "CWE-321"));
    }

    #[test]
    fn detects_sqli_command_injection_xss_and_deserialization() {
        let py_code = r#"
def handle_request(cursor, user_id, cmd_arg, blob):
    cursor.execute(f"SELECT * FROM users WHERE id = {user_id}")
    os.system(f"ping -c 1 {cmd_arg}")
    data = pickle.loads(blob)
    cfg = yaml.load(blob)
    return data
"#;
        let findings = scan_content_for_review("app/handler.py", py_code);
        assert!(findings.iter().any(|f| f.cwe == "CWE-89"), "Should detect SQLi");
        assert!(findings.iter().any(|f| f.cwe == "CWE-78"), "Should detect Command Injection");
        assert!(findings.iter().any(|f| f.cwe == "CWE-502"), "Should detect Insecure Deserialization");

        let js_code = r#"
element.innerHTML = `${req.query.bio}`;
const token = Math.random();
"#;
        let js_findings = scan_content_for_review("src/view.js", js_code);
        assert!(js_findings.iter().any(|f| f.cwe == "CWE-79"), "Should detect DOM XSS");
        assert!(js_findings.iter().any(|f| f.cwe == "CWE-338"), "Should detect weak PRNG for token");
    }

    #[test]
    fn detects_tls_bypass_jwt_none_ssrf_and_cicd_injection() {
        let code = r#"
let client = reqwest::Client::builder().danger_accept_invalid_certs(true).build();
let resp = reqwest::get(req.query.target_url);
let decoded = jwt.decode(token, algorithms=["none"]);
let run_step = "${{ github.event.pull_request.title }}";
"#;
        let findings = scan_content_for_review("src/net.rs", code);
        assert!(findings.iter().any(|f| f.cwe == "CWE-295"), "Should detect TLS bypass");
        assert!(findings.iter().any(|f| f.cwe == "CWE-918"), "Should detect SSRF");
        assert!(findings.iter().any(|f| f.cwe == "CWE-347"), "Should detect JWT alg none");
        assert!(findings.iter().any(|f| f.cwe == "CWE-78"), "Should detect GitHub Actions injection");
    }

    #[test]
    fn clean_production_code_triggers_zero_false_positives() {
        let clean_rs = r#"
use std::env;

pub fn fetch_user_profile(user_id: i64) -> Result<String, String> {
    let api_key = env::var("OPENAI_API_KEY").map_err(|e| e.to_string())?;
    if api_key.is_empty() {
        return Err("missing key".to_string());
    }
    Ok(format!("user:{user_id}"))
}
"#;
        let findings = scan_content_for_review("src/service.rs", clean_rs);
        assert!(
            findings.is_empty(),
            "Expected 0 findings on clean code, got: {findings:?}"
        );
    }

    #[test]
    fn multibyte_utf8_secret_preview_never_panics() {
        // Place multi-byte UTF-8 characters directly across byte index 10 of matched secret prefixes
        let code = r#"
const a = "sk-proj-aé🔥🚀こんにちは1234567890abcdefghijklmnopqrstuvwxyz";
const b = "ghp_12345🔥éàこんにちは1234567890abcdefghijklmnopqrstuvwxyz";
"#;
        let findings = scan_content_for_review("src/secrets_utf8.ts", code);
        assert!(findings.iter().any(|f| f.cwe == "CWE-798" && f.message.contains("OpenAI")));
        assert!(findings.iter().any(|f| f.cwe == "CWE-798" && f.message.contains("GitHub")));
    }
}
