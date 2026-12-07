# Deploying the sync server

Every push to `main` that passes the server tests builds `eninotes-server` and
sends it over SSH to `eninotes-deploy`, which installs it, restarts the service
and checks `/health`. If the new binary does not answer, the previous one is
restored and the job fails. An identical binary is left alone.

Target: Ubuntu 24.04, x86_64, with MySQL and Caddy installed on the system.
Complete the steps below **before** the first merge into `main`.

## 1. Before you start

- `uname -m` prints `x86_64`.
- `ss -ltnp | grep 8080` prints nothing: the port must be free.
- The MySQL database and user exist.
- The Vault secret `secret/eninotes/server` has `database_url`, `jwt_secret`
  (32 characters or more), `account_email` and `account_password`. The
  connection string ends in `?ssl-mode=required`.
- You have a Vault token that can only read that secret, created as periodic
  and orphan:

  ```hcl
  path "secret/data/eninotes/server" {
    capabilities = ["read"]
  }
  ```

  ```
  write auth/token/create-orphan policies=eninotes-server period=768h
  ```

  The server renews it daily. After 32 days stopped, create a new one.

## 2. The service, on the VPS

```bash
git clone https://github.com/Enekoiza/eninotes.git
cd eninotes            # before the first merge: git switch <branch>

sudo useradd --system --no-create-home --shell /usr/sbin/nologin eninotes

sudo install -d -m 700 /etc/eninotes
sudo install -m 600 /dev/null /etc/eninotes/token
read -rs -p "Vault token: " VT; echo
printf 'VAULT_TOKEN=%s\n' "$VT" | sudo tee /etc/eninotes/token > /dev/null
unset VT

sudo install -m 644 deploy/eninotes-server.service /etc/systemd/system/
sudo nano /etc/systemd/system/eninotes-server.service   # set your Vault address
sudo systemctl daemon-reload
sudo systemctl enable eninotes-server                   # it starts on the first deployment
```

## 3. The deployment user, on the VPS

```bash
sudo useradd --create-home --shell /bin/bash eninotes-deploy
sudo install -m 755 deploy/eninotes-deploy /usr/local/sbin/eninotes-deploy
echo 'eninotes-deploy ALL=(root) NOPASSWD: /usr/local/sbin/eninotes-deploy ""' |
  sudo tee /etc/sudoers.d/eninotes-deploy > /dev/null
sudo chmod 440 /etc/sudoers.d/eninotes-deploy
sudo visudo -cf /etc/sudoers.d/eninotes-deploy
```

Create a key on your PC, used only for this, with no passphrase:

```bash
ssh-keygen -t ed25519 -N "" -C eninotes-deploy -f eninotes_deploy
```

On the VPS, authorise the public key so that it can do nothing but deploy.
Replace `PUBLIC_KEY` with the line in `eninotes_deploy.pub`:

```bash
sudo install -d -m 700 -o eninotes-deploy -g eninotes-deploy /home/eninotes-deploy/.ssh
echo 'restrict,command="sudo /usr/local/sbin/eninotes-deploy" PUBLIC_KEY' |
  sudo tee /home/eninotes-deploy/.ssh/authorized_keys > /dev/null
sudo chown eninotes-deploy:eninotes-deploy /home/eninotes-deploy/.ssh/authorized_keys
sudo chmod 600 /home/eninotes-deploy/.ssh/authorized_keys
```

If `sshd_config` has `AllowUsers`, add `eninotes-deploy`. The SSH port must be
reachable from GitHub's runners.

## 4. Caddy

Add the block in `Caddyfile.example` to your Caddyfile with your domain, then
`sudo systemctl reload caddy`.

## 5. GitHub

Under **Settings → Environments**, create `production`, restrict its deployment
branches to `main` and add these environment secrets:

| Secret | Value |
|---|---|
| `DEPLOY_HOST` | Host name or IP of the VPS |
| `DEPLOY_PORT` | SSH port; only needed if it is not 22 |
| `DEPLOY_SSH_KEY` | Whole content of the private key `eninotes_deploy` |
| `DEPLOY_KNOWN_HOSTS` | Output of `ssh-keyscan -t ed25519 <DEPLOY_HOST>` (add `-p <port>` if not 22) |

Check that the scanned key is really your server's: `ssh-keygen -lf` on the
`ssh-keyscan` output must match `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`
run on the VPS. Then delete the private key from your PC.

Anyone who can merge into `main`, or who holds that key, can run code on the VPS
with access to the server's secrets.

## 6. The claude.ai connector

The server also speaks MCP at `https://<your domain>/mcp`; Caddy needs nothing
more. To connect claude.ai:

1. In the desktop app, open **Integración con Claude** and, under **Conector de
   claude.ai**, generate a key. It is shown once.
2. In claude.ai, open **Customize → Connectors → Add custom connector** and
   enter the URL (**Copiar URL del conector**).
3. Choose **API key** as the sign-in method, paste the key and send it as
   **Authorization: Bearer**. If the dialog offers no **API key**, choose
   **No sign-in** and, under **Request headers**, add `authorization` with
   the value `Bearer ` followed by the key: there claude.ai sends the value
   as typed and adds no prefix.

The key does not expire. Only this key opens `/mcp`; the key of your PCs is
refused there. Revoking it in the app cuts claude.ai off at once and leaves the
key of your PCs alone; the permissions and limits are shared by both. Anyone who
holds the key can use it from anywhere, so revoke it if it may have leaked.

## Afterwards

- Check: `curl https://<your domain>/health` prints `ok`.
- Logs: `sudo journalctl -u eninotes-server -n 100`.
- Once the account exists, you can remove `account_password` from Vault.
- The unit file and `eninotes-deploy` are not deployed automatically: copy them
  again when they change (`systemctl daemon-reload` after the unit file). Until
  the unit file has `KillSignal=SIGINT`, a restart cuts the requests in progress.
- Database migrations are not undone by a rollback, so each one must work with
  the previous release.
