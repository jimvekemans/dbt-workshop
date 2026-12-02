import { createContext, useContext } from 'react'

/** The global dialogs, openable from anywhere (header badge, status row, not-found screen). */
export interface Ui {
  openMode: () => void
  openSwitcher: () => void
  /** "Vraag het aan Claude"; with a question it is asked at once. */
  openAsk: (question?: string) => void
}
export const UiContext = createContext<Ui>({ openMode: () => undefined, openSwitcher: () => undefined, openAsk: () => undefined })
export const useUi = (): Ui => useContext(UiContext)
