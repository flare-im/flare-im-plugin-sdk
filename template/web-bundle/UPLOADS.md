# Private upload slot example

For a page bundle with private uploads, declare `selectFile` in `bundle.json`'s `capabilities` and the plugin manifest's `clientExtensions.nativeCapabilities`. Add the slot to `bundle.json` and run `flare-plugin bundle pack` to copy it into the signed manifest declaration.

```json
{
  "uploads": [{
    "id": "attachment",
    "accept": ["image/jpeg", "image/png", "application/pdf"],
    "maxBytes": 5242880,
    "protected": true,
    "upload": {
      "prepareOperation": "example.notice.materials.prepare",
      "completeOperation": "example.notice.materials.complete",
      "purpose": "attachment"
    },
    "readOperation": "example.notice.materials.read_own"
  }]
}
```

Replace the illustrative routes with the plugin's private upload commands and its owner-scoped query. The query accepts `{fileId}` and returns a short-lived `{readUrl}`. Keep it out of the bundle's direct operations. In the page's click handler, call `host.capability("selectFile", { upload: "attachment" })`. Pass the returned `fileId` to the business command, or call `ui.viewProtected({ fileId, upload: "attachment" })` to open an authorized image in the host. The slot can upload PDF files. Previewing a PDF returns `unavailable`.

In the development host, a click opens the file picker for the declared types. A `capability` function in `dev-mocks.mjs` can return a synthetic `{fileId, contentType, size}` for automated demos.
