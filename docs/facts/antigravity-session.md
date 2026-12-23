# The Antigravity session

What [Not measured](not-measured.md#antigravity) lists about Antigravity, measured by hand with
throwaway Google accounts: on a macOS user account made for it (AGENTS.md), on
[the session machine](../../AGENTS.md#the-session-machine), and on
[the Linux session machines](../../AGENTS.md#the-linux-session-machines). Each step records
names, byte lengths, exit codes and an eight-character fingerprint, never a token, an email or a
file's contents. `fp` below is that fingerprint, run on a file it reads and printing nothing of
it but the hash.

## Before the session

- Two throwaway Google accounts, called A and B here, each signed in to Antigravity once on a
  browser profile that holds no real login.
- agy from Google's installer, at the version under test. On macOS and Windows, the Antigravity
  app and the Antigravity IDE as Google ships them.
- Pitboard from the build under test, with Antigravity listed.

On macOS and Linux:

```sh
fp() { jq -r '.token.refresh_token' "$1" | shasum -a 256 | cut -c1-8; }
agy --version
```

## 1. The private sign-in

Signs A in to a private home with no keychain, as Pitboard does (`agy_sign_in`).

```sh
D=$(mktemp -d)
HOME="$D" AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true AGY_CLI_CDE_AUTH_ACTION=login agy
```

Open the address it prints, sign in as A, paste the code. Then record:

```sh
find "$D" -type f -exec wc -c {} +
S=$([ -e "$D/.gemini/antigravity-unified-session" ] && echo -unified)
echo "slot: ${S:-legacy}"
jq -c 'keys' "$D/.gemini/jetski-standalone-oauth-token$S"
for user in antigravity antigravity-unified; do
  security find-generic-password -s gemini -a "$user" >/dev/null 2>&1; echo $?
done
```

`S` names the slot the sign-in used (`agy_two_slots`), and the steps below read it. Expected: the
login only in `.gemini/jetski-standalone-oauth-token$S`, and on macOS `44` twice from `security`
where nothing signed in to Antigravity outside the session.

On Windows, set `$env:USERPROFILE` and `$env:HOME` to the scratch folder instead, and record
what `agy` prints where it asks for the code, since its build has no `/dev/tty`. List the
Credential Manager names with `cmdkey /list:gemini*`, names only.

## 2. What /usage names

```sh
mkdir -p "$D/.gemini/antigravity-cli"
cp "$D/.gemini/jetski-standalone-oauth-token$S" "$D/.gemini/antigravity-cli/antigravity-oauth-token$S"
HOME="$D" AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true agy -p "/usage" --output-format json \
  | jq '[.command.data.groups[] | {name, buckets: [.buckets[] |
      {name, window, fraction: (.remaining_fraction != null), reset: (.reset_time != null)}]}]'
```

Record the group names, bucket names and windows. Pitboard reads a window as five hours or a
week only where it says so (`agy::run::length_of`).

Then ask with the access token alone, as Pitboard does for the login in use, within the hour the
token lasts and with nothing on a terminal, as a run of Pitboard's has none:

```sh
F=$(mktemp -d); cp -R "$D/.gemini" "$F/"
L=".gemini/antigravity-cli/antigravity-oauth-token$S"
rm "$F/.gemini/jetski-standalone-oauth-token$S"
jq -c 'del(.token.refresh_token)' "$D/$L" >"$F/$L"
HOME="$F" AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true perl -MPOSIX -e 'fork and exit wait; setsid; exec @ARGV' \
  agy -p "/usage" --output-format json </dev/null | jq '.status'
```

Record the slot, the status and whether a browser opened. None should.

## 3. Whether a renewal replaces the refresh token

```sh
fp "$D/.gemini/antigravity-cli/antigravity-oauth-token$S"
jq -r '.token.expiry' "$D/.gemini/antigravity-cli/antigravity-oauth-token$S"
```

Wait past that expiry, about an hour, run step 2's `agy -p "/usage"` again, and record both
again. A new expiry with the same fingerprint is a renewal that kept the refresh token.

## 4. Whether /logout revokes

```sh
E=$(mktemp -d); cp -R "$D/.gemini" "$E/"
HOME="$D" AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true agy
```

Type `/logout`, quit, then run step 2's command with `HOME="$E"`, and record its exit code and
`.status`. Exit 0 is a login `/logout` left working, so a park may be a copy.

## 5. Pitboard end to end

With Pitboard's app:

1. Sign in to the Antigravity app as A. Add the Antigravity account signed in: the Add sheet
   shows Google's terms, and Continue adds it.
2. Add another Antigravity account, signing in as B in the browser, pasting the code.
3. With the Antigravity app open and nothing else of Antigravity running, switch to A: record
   whether the app asks to quit Antigravity, quits it, switches and opens it again.
4. With an `agy` session running, switch to B: record `login_held` and what it names.
5. Open the IDE after a switch made while it was closed: record which account it shows, and
   whether `pitboard status` still names the account switched to after the IDE quits.
6. Record each account's usage row, and `pitboard doctor --json`'s `agy_` checks' codes and
   levels.

On macOS, also record the login's size in the keychain, as a length only:

```sh
security find-generic-password -s gemini -a "antigravity$S" -w | wc -c
```

## 6. What holds the login, by name

With the app, the IDE and an `agy` session open, record each program's name and which of them
started it, never its arguments: `ps -axo pid,ppid,comm | grep -iE
'agy|antigravity|language_server'` on macOS and Linux, and `Get-CimInstance Win32_Process |
Where-Object Name -match 'agy|antigravity|language_server' | Select ProcessId,
ParentProcessId, Name, ExecutablePath` on Windows. Pitboard counts an `agy` the IDE starts from
outside its bundle as the IDE by its parent (`holder::classify_listed`).

## Results

Write each result here with the machine, the system and agy's version, then move what it
settles from [Not measured](not-measured.md#antigravity) into agy's register, as
[Tool registers](../../CONTRIBUTING.md#tool-registers) says.

| Step | macOS | Windows | Linux |
| --- | --- | --- | --- |
| 1. Private sign-in | | | |
| 2. /usage names | | | |
| 2. /usage with the access token alone | | | |
| 3. Refresh token kept | | | |
| 4. /logout revokes | | | |
| 5. End to end | | | |
| 6. Program names | | | |
