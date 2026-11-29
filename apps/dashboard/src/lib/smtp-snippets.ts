/** Copy-and-paste SMTP configuration for common frameworks. */

export interface SmtpConnection {
  host: string
  port: number
  username: string
  /** Unknown only if the engine cannot decrypt it. */
  password?: string | null
}

export const PASSWORD_PLACEHOLDER = "<your-password>"

export interface Snippet {
  id: string
  label: string
  /** Where the text goes. */
  file: string
  code: string
}

export function smtpSnippets({
  host,
  port,
  username,
  password: known,
}: SmtpConnection): Snippet[] {
  const password = known ?? PASSWORD_PLACEHOLDER
  // Generated usernames and passwords are alphanumeric, so no quoting rules of
  // the target languages can be broken by them.
  return [
    {
      id: "env",
      label: ".env",
      file: ".env",
      code: `MAIL_HOST=${host}
MAIL_PORT=${port}
MAIL_USERNAME=${username}
MAIL_PASSWORD=${password}
MAIL_ENCRYPTION=null`,
    },
    {
      id: "laravel",
      label: "Laravel",
      file: ".env",
      code: `MAIL_MAILER=smtp
MAIL_HOST=${host}
MAIL_PORT=${port}
MAIL_USERNAME=${username}
MAIL_PASSWORD=${password}
MAIL_ENCRYPTION=null`,
    },
    {
      id: "node",
      label: "Node.js",
      file: "Nodemailer",
      code: `const transporter = nodemailer.createTransport({
  host: "${host}",
  port: ${port},
  secure: false,
  ignoreTLS: true,
  auth: {
    user: "${username}",
    pass: "${password}",
  },
})`,
    },
    {
      id: "django",
      label: "Django",
      file: "settings.py",
      code: `EMAIL_BACKEND = "django.core.mail.backends.smtp.EmailBackend"
EMAIL_HOST = "${host}"
EMAIL_PORT = ${port}
EMAIL_HOST_USER = "${username}"
EMAIL_HOST_PASSWORD = "${password}"
EMAIL_USE_TLS = False`,
    },
    {
      id: "rails",
      label: "Rails",
      file: "config/environments/development.rb",
      code: `config.action_mailer.delivery_method = :smtp
config.action_mailer.smtp_settings = {
  address: "${host}",
  port: ${port},
  user_name: "${username}",
  password: "${password}",
  authentication: :plain,
  enable_starttls_auto: false
}`,
    },
    {
      id: "curl",
      label: "curl",
      file: "Send a test message",
      code: `printf 'From: app@example.com\\r\\nTo: you@example.com\\r\\nSubject: Hello LOC MAIL\\r\\n\\r\\nIt works.\\r\\n' |
  curl --url "smtp://${host}:${port}" \\
    --user "${username}:${password}" \\
    --mail-from app@example.com --mail-rcpt you@example.com \\
    --upload-file -`,
    },
  ]
}
