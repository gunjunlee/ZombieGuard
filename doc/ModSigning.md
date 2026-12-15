# Mod Signing

Mod signing is ZombieBuddy's way to verify that a Java mod JAR was approved by the author key it claims to come from.

It is not a safety guarantee. It is an identity and integrity check.

---

## The Short Version

A signed Java mod has two files:

- `YourMod.jar` - the Java code that will be loaded.
- `YourMod.jar.zbs` - a small signature file next to the JAR.

ZombieBuddy checks that:

1. The `.zbs` file names a SteamID64 author ID.
2. The JAR's SHA-256 hash matches the signed payload.
3. The signature was made by a public key associated with that SteamID64 in the offline publisher list.
4. If the mod is installed from Steam Workshop and the uploader ID is known, the signer SteamID64 matches the Workshop item uploader.

If all checks pass, ZombieBuddy knows: this exact JAR was signed by a key associated with that author identity.

Verification is offline. This fork performs no network key lookup. The offline publisher list combines the verified historical snapshot with two independently checked public signing keys.

---

## What Signing Proves

Signing proves file integrity:

- The JAR has not changed since it was signed.
- A copied `.zbs` file cannot validate a different JAR.
- If someone edits, repacks, or injects code into the JAR, the signature stops matching.

Signing also proves key identity:

- The signature was made by the private key corresponding to an accepted public key.
- The public key is associated with the signer SteamID64 through the offline publisher list.

Signing can support author trust:

- A user can approve one signed mod and choose to trust that author.
- Later JARs signed by the same trusted author key can be allowed without asking again.

---

## What Signing Does Not Prove

Signing does not prove that the mod is safe.

A malicious author can sign malicious code. A signature only says who signed the file, not whether the code is good.

Signing does not prove that the code was reviewed.

ZombieBuddy does not inspect source code, decompile JARs, or judge behavior.

Signing does not protect users if the author's private key is stolen.

If a private key leaks, someone else may be able to sign files as that author until the key is removed or replaced.

Signing does not automatically make unsigned mods bad.

Unsigned mods may be legitimate, especially during development or before an author has set up signing. ZombieBuddy can still ask users to approve unsigned mods depending on policy.

---

## Why Steam Identity Is Used

The public key alone is hard for users to understand. A SteamID64 gives ZombieBuddy a stable author identity to show and store trust against.

Steam identity is used for:

- displaying an author in the approval UI
- storing trusted-author decisions
- mapping the author to keys in the offline publisher list
- checking that a signed Workshop mod was signed by the Workshop uploader, when that information is available

This prevents trust from being attached to a vague "some key". Instead, the trust decision is "trust signed Java mods from this Steam author".

Important: Steam identity is not magic security. It answers "is this the same author identity?" It does not answer "is this author trustworthy?"

---

## Bundled Authors Snapshot

ZombieBuddy ships a signed `authors.json` snapshot. Entries look like:

```json
{
  "id": 76561198012345678,
  "name": "Author name",
  "keys": ["64 hex public key"]
}
```

The build packages the historical signed file unchanged. The loader verifies its signature before combining it with the reviewed Viewpoint and MooGL identities compiled in KnownAuthors. A missing or invalid snapshot yields no signing identities. Conflicting IDs are rejected.

The [Workshop checks](../tests/workshop/README.md) bind the observed public keys to the uploader IDs and signed JARs. Signature verification does not set a trusted author, approve a JAR or grant preload permission.

### Why not just use the display name?

Steam display names are not reliable author identities.

They can change at any time, may contain formatting or confusing impersonation text, and may be unavailable. A live name is therefore not a good thing to store as a trust label.

The stable identity is the SteamID64. The snapshot provides a curated human-readable name for that stable ID. If no known name is available, ZombieBuddy can still show the raw SteamID64.

---

## What Is Signed

ZombieBuddy signs a canonical payload based on:

```text
ZBS:<SteamID64>:<JAR_SHA256>
```

The same author may need to use the same signed JAR in local installs, test builds, mirrors, or multiple Workshop items. When a Workshop uploader ID is available, ZombieBuddy checks it separately against the signer SteamID64.

---

## The `.zbs` File

A `.zbs` file is stored next to the JAR:

```text
YourMod.jar
YourMod.jar.zbs
```

The sidecar contains:

```text
ZBS
SteamID64:<author steam id>
Signature:<ed25519 signature hex>
```

Users and mod packs should distribute the `.zbs` file together with the JAR. If the `.zbs` file is missing, the mod is treated as unsigned.

---

## Public And Private Keys

The author keeps a private key locally. This key should not be shared or committed to a repository.

The public key must be present in the offline publisher list for ZombieBuddy to verify signatures. The private key signs mod JARs; the public key verifies them.

---

## Trust Author

When ZombieBuddy shows a signed mod, the user may choose to trust the author.

If the user trusts the author:

- ZombieBuddy records trust for that author's SteamID64.
- Future JARs signed by that author can be allowed automatically.
- The JAR still has to verify cryptographically.

Trust does not mean "allow any file with this SteamID64 written in it". The signature must still match the JAR and the author's public key.

---

## Failure Cases

Common signature failure cases:

- `YourMod.jar.zbs` is missing.
- The JAR was rebuilt after signing, but the `.zbs` file was not regenerated.
- The `.zbs` file belongs to another JAR.
- The public key is missing from the offline publisher list.
- The public key in the snapshot is malformed.
- The signer SteamID64 does not match the Workshop item uploader.
- The author's private key or configured SteamID64 is wrong.

---

## Advice For Mod Authors

- Keep your private key private.
- Sign the final JAR you distribute.
- Regenerate the `.zbs` file after every JAR rebuild.
- Distribute `YourMod.jar.zbs` alongside `YourMod.jar`.
- Verification requires your public key in the offline publisher list; this fork has no runtime key fetch or bundled Gradle signing task.
- Do not promise that signing means your mod is "safe". Say that signing lets users verify the JAR came from your author key and was not changed after signing.

For signing mechanics and the `.zbs` format, see [Modding Guide](ModdingGuide.md#signing-your-mod-optional).
