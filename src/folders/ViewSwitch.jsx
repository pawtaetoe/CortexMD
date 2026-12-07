import { VIEWS } from '../pages/pageViews.js'
import { SegmentedControl } from '../ui/SegmentedControl.jsx'

// The Document / Table / Kanban strip of a page with sub-pages, in its page bar.
export function ViewSwitch({ view, onChange }) {
  return (
    <div className="shrink-0">
      <SegmentedControl label="Show page as" options={VIEWS} value={view} onChange={onChange} />
    </div>
  )
}
