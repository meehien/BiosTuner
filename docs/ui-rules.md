# Layout rules of the UI

These are the rules every page and dialog of BiosTuner follows. The test layout.rs of the desktop crate checks them by opening every page and dialog at window widths of 1080, 1360 and 1920 px. It fails on any text that is cut, overlaps another text or leaves the window, and on any button smaller than 24x24 px.

## Text

All text of the UI is a Label (theme.slint), which knows whether its text fits on its line or in its height. Text wraps instead of being cut: names and prose wrap at words, a file name wraps at its hyphens and a hash wraps at any character. Only places of fixed width may shorten a text (the tree, the breadcrumbs and the cells of the overview), because nothing else there can give way, and there the whole text shows on hover. Help text and release notes show two lines with a link to the rest on a line of its own below them, so that the link never lies on the text.

No two texts overlap and no text leaves the window. A box sizes itself from its content and never fills its parent by default, since a text box that is taller than its text can lie over the next one even when nothing shows on screen.

## Sizes

A box takes the height of what it holds. Boxes side by side (the cards of the BIOS update, the tiles of the sub-pages) take the height of the tallest one in their row, and never a fixed number. The control of a setting has a fixed column of 260 px (210 px below a window width of 1240 px) so the controls of a page line up. A control that needs more room than that uses its compact form: segments become a list when their labels do not fit, which the row measures instead of guessing. The value of a list wraps inside its box, which then grows.

## Placement

The buttons of a page go in its head, right aligned and level with the bottom of the title block. When the title block would get less than 320 px the buttons go on a line of their own below it, again right aligned. The buttons of a card or a dialog go at its bottom right with the main one last, and those of a row at its right end, centred on it. Marks of a name (the lock, the changed chip, copy) follow the name. Values and marks of a row whose name wraps align with its first line.

A button is at least 24x24 px, which is the target size of WCAG 2.2, and an icon in it is 14 or 16 px. Buttons that show only on hover (move and close of a card, copy of a name) fade in over 120 ms in a place that is always kept for them, so nothing moves when they show. The area that shows them on hover holds them as its children, since a TouchArea of Slint keeps its hover only over its own children and loses it to one next to it. A card is moved by its title row or by its move button, as Atlassian and PatternFly do for cards.

A list of checks or values has one item per line. A row of short items (chips, the tools of a page) stays on one line, as long as it fits.

## Status bar

The status bar shows only what can change while the app runs. That is the source of the values, the drive with its profiles, the changes not saved and the CPU. A warning is added only when something is wrong (the firmware variables cannot be read or the catalogue is for another BIOS). An item that leads somewhere opens it when it is clicked.
