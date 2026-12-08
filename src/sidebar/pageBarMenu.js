import { createContext } from 'react'

// The page whose ⋯ menu is open from its page bar, or null. Read by that button alone, so
// the note around it doesn't render again as the menu opens and closes.
export const PageBarMenu = createContext(null)
