import { invoke } from '@tauri-apps/api/core'

// Thin wrappers over the Tauri vault commands (src-tauri/src/commands.rs).
// Failures reject with `{ code, message }`, where `message` is safe to show.

export const noteFolders = () => invoke('note_folders')

export const listNotes = () => invoke('list_notes')

// Resolves to `{ frontmatter, body, review }`.
export const readNote = (path) => invoke('read_note', { path })

// Resolves to `{ status: 'saved', note, merged }`, `{ status: 'conflict', note, copy }`
// or `{ status: 'deleted', copy }`.
export const saveNote = (path, base, body) => invoke('save_note', { path, base, body })

export const searchNotes = (query) => invoke('search_notes', { query })

export const createNote = (noteType) => invoke('create_note', { noteType })

// Message for a rejected command, falling back for unexpected failures.
export function errorMessage(error) {
  return error?.message ?? 'Something went wrong. Try again.'
}
