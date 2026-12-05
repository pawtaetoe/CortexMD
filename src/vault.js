import { invoke } from '@tauri-apps/api/core'

// Thin wrappers over the Tauri vault commands (src-tauri/src/commands.rs).
// Failures reject with `{ code, message }`, where `message` is safe to show.

export const noteFolders = () => invoke('note_folders')

export const listNotes = () => invoke('list_notes')

// Resolves to `{ frontmatter, body, review, properties }`; `properties` is `null` when the
// frontmatter is not valid YAML.
export const readNote = (path) => invoke('read_note', { path })

// Resolves to `{ status: 'saved', note, merged }`, `{ status: 'conflict', note, copy }`
// or `{ status: 'deleted', copy }`.
export const saveNote = (path, base, frontmatter, body) =>
  invoke('save_note', { path, base, frontmatter, body })

// Applies `[key, value]` edits to a frontmatter block (`null` removes a key) without
// touching any file. Resolves to `{ frontmatter, properties }`.
export const setProperties = (frontmatter, edits) =>
  invoke('set_properties', { frontmatter, edits })

export const searchNotes = (query) => invoke('search_notes', { query })

export const createNote = (noteType) => invoke('create_note', { noteType })

// Message for a rejected command, falling back for unexpected failures.
export function errorMessage(error) {
  return error?.message ?? 'Something went wrong. Try again.'
}
