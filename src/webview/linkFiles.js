// Files a page embeds, as the link's API names and serves them.

// Where an embed's `src` (`<id>.<ext>`) lives: the vault's attachments folder.
export const attachmentPath = (src) => (src.includes('/') ? src : `.attachments/${src}`)

// An upload's `embed` as the editor's `{ src, name }`: the embed's Markdown,
// `![[<id>.<ext>|Name]]`, or its bare `<id>.<ext>`, named `name`.
export function embedOf(embed, name) {
  const match = /^!\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\]\s*$/.exec(embed.trim())
  if (match) return { src: match[1].trim(), name: match[2]?.trim() ?? null }
  return { src: embed.trim(), name }
}

// The editor's `EmbedView` options for the link: each file's address and size, and Open in
// a new tab, where the server's headers decide between showing and downloading.
export function linkEmbeds(api) {
  return {
    describe: async (src) => {
      const path = attachmentPath(src)
      try {
        const { size } = await api.fileInfo(path)
        return { url: api.fileUrl(path), size }
      } catch (error) {
        throw { problem: error?.notFound ? 'No access' : 'Couldn’t load this file.' }
      }
    },
    open: async (src) => {
      window.open(api.fileUrl(attachmentPath(src)), '_blank', 'noopener,noreferrer')
    },
  }
}
