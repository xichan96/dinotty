import type { PaneLayout } from './pane'
import type { Template as WireTemplate } from './generated'
import type { ApplyTemplateResult as WireApplyTemplateResult } from './generated'

export type {
  ApplyTemplateBody,
  CreateTemplateBody,
  ListTemplatesQuery,
  PaneOverride,
  TemplateActionResponse,
  TemplateListResponse,
  TemplateScope,
  UpdateTemplateBody,
} from './generated'

/**
 * A template as the UI sees it: the generated wire shape with its `layout`
 * narrowed to the pane model the preview renders. The server types the field
 * as unvalidated JSON, like every layout on the wire.
 */
export type LayoutTemplate = Omit<WireTemplate, 'layout'> & { layout: PaneLayout }

export type ApplyTemplateResult = Omit<WireApplyTemplateResult, 'layout'> & {
  layout: PaneLayout
}

/** What the picker needs from a listed template. */
export type TemplateIndexEntry = Pick<
  WireTemplate,
  'id' | 'name' | 'scope' | 'workspace_id' | 'updated_at'
>
