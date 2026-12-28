# Shallow Obsidian resource collections (S3a)

This slice implements the first recognizable resource collection under the agreed
product category “资料与资源”. It targets local folders, including Git-managed
textbook/notes vaults, rather than categorizing each Markdown file as a project.

- Use the existing R4 shallow inventory (three levels by default). Ordinary direct
  `.obsidian` directories identify potential roots. A known nonempty configuration
  filename and an observed non-README ordinary Markdown file under the nearest
  vault provide positive structure evidence. Configuration and note *contents*
  are never read; only pinned local metadata and identities are used. A fixed
  set of configuration filenames may be inspected at the visible depth boundary,
  without additional enumeration. A boundary with no visible note remains pending.
- No independent resource is inferred from Markdown/README, an image, Git alone,
  or an arbitrary directory. Links and excluded dependency/cache locations do
  not supply positive evidence. A reliably identified vault with insufficient
  configuration/note evidence is displayed under “未分类”, with a specific reason.
- Store and query one physical directory candidate per observed root/volume
  instance in the existing v11 physical-candidate table with source family
  `resource_collections` and a separate stable ID namespace; no database schema
  or migration changes. Re-observation updates evidence and retains history.
  It never registers a formal asset.
- The normal list shows a verified collection rather than same-path older/equal
  revision heuristic project/software names. Raw groups and original reports
  remain unchanged; reliable installed registrations and formal manually
  confirmed assets are not hidden. No descendant ownership is inferred.
- This is structure evidence, not proof of Obsidian execution or content identity.
  Ordinary file contents, private note names in the collection proof, plugin
  configuration text, and unrelated directories are not collected for this
  feature. It does not change model, archive, or installation recognition.
