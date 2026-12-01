import type { Visual } from '../api/types'
import { FlowVisual } from './FlowVisual'
import { TimelineVisual } from './TimelineVisual'
import { CompareVisual } from './CompareVisual'

/** `shown` and `showCaption` build a picture up piece by piece on the audience screen (see `visualPieces`); absent = everything. */
export function VisualView({ visual, compact, shown, showCaption }: { visual: Visual; compact?: boolean; shown?: number; showCaption?: boolean }) {
  switch (visual.type) {
    case 'flow':
      return <FlowVisual visual={visual} compact={compact} shown={shown} showCaption={showCaption} />
    case 'timeline':
      return <TimelineVisual visual={visual} compact={compact} shown={shown} showCaption={showCaption} />
    case 'compare':
      return <CompareVisual visual={visual} compact={compact} shown={shown} showCaption={showCaption} />
  }
}
