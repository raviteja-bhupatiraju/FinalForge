-- | Event handlers of the control gallery (unit1.rfm): one form that shows the CCL controls, page by page.
--
-- Final Forge adds a function here when you double-click an event; the rest of the file is yours.  The form's
-- components are in Unit1Form.hs, which Final Forge keeps in step with the designer: @memo1 form@ is the memo.
--
-- How to read this file.  Every control and its starting state is in @unit1.rfm@ (open it in the designer, or press
-- Alt+F12 for its text).  A handler is a plain function named after the method the form names
-- (@OnClick = GreetButtonClick@ is 'greetButtonClick'):
--
-- * @Form1 -> IO ()@ when it needs only the form's controls;
-- * @Form1 -> Button -> IO ()@ when it also wants the control that fired the event (the sender);
-- * @Form1 -> PaintBox -> PaintArgs -> IO ()@ when the event has arguments.
--
-- Each control module is used qualified (@Edit.text@, @Label.setCaption@): a getter and a setter per property, a
-- function per method.  The sections below follow the pages of the form, left to right.
module Unit1 where

import Control.Monad (forM_, when)
import qualified Ccl.Action as Action
import qualified Ccl.BitBtn as BitBtn
import Ccl.Args (PaintArgs, SelectCellArgs, selectCellCol, selectCellRow)
import qualified Ccl.Canvas as Canvas
import qualified Ccl.CheckBox as CheckBox
import qualified Ccl.CheckListBox as CheckListBox
import qualified Ccl.ColorBox as ColorBox
import qualified Ccl.ColorDialog as ColorDialog
import qualified Ccl.ColorListBox as ColorListBox
import qualified Ccl.ComboBox as ComboBox
import qualified Ccl.DateTimePicker as DateTimePicker
import qualified Ccl.Edit as Edit
import qualified Ccl.FindDialog as FindDialog
import qualified Ccl.FloatSpinEdit as FloatSpinEdit
import qualified Ccl.FontDialog as FontDialog
import qualified Ccl.Form as Form
import qualified Ccl.KpiCard as KpiCard
import qualified Ccl.Label as Label
import qualified Ccl.LinearGauge as LinearGauge
import qualified Ccl.ListBox as ListBox
import qualified Ccl.ListView as ListView
import qualified Ccl.MaskEdit as MaskEdit
import qualified Ccl.Memo as Memo
import qualified Ccl.MonthCalendar as MonthCalendar
import qualified Ccl.OpenDialog as OpenDialog
import qualified Ccl.PageControl as PageControl
import qualified Ccl.PaintBox as PaintBox
import qualified Ccl.ProgressBar as ProgressBar
import qualified Ccl.RadialGauge as RadialGauge
import qualified Ccl.RadioGroup as RadioGroup
import qualified Ccl.SaveDialog as SaveDialog
import qualified Ccl.ScrollBar as ScrollBar
import qualified Ccl.SelectDirectoryDialog as SelectDirectoryDialog
import qualified Ccl.Shape as Shape
import qualified Ccl.SpinEdit as SpinEdit
import qualified Ccl.StatusBar as StatusBar
import qualified Ccl.StringGrid as StringGrid
import qualified Ccl.TabControl as TabControl
import qualified Ccl.TaskDialog as TaskDialog
import qualified Ccl.Timer as Timer
import qualified Ccl.ToggleBox as ToggleBox
import qualified Ccl.TrackBar as TrackBar
import qualified Ccl.TrayIcon as TrayIcon
import qualified Ccl.TreeView as TreeView
import qualified Ccl.WebView as WebView
import Gallery
import Ccl (Rect (..))
import Unit1Form

-- ---------------------------------------------------------------------------------------------------------------
-- Helpers
-- ---------------------------------------------------------------------------------------------------------------

-- | Writes to the status bar (the one at the bottom of the window).
status :: Form1 -> String -> IO ()
status form = StatusBar.setSimpleText (statusBar1 form)

-- | Writes a line to the log on the Menus page.
logLine :: Form1 -> String -> IO ()
logLine form = Memo.append (logMemo form)

-- | Shows the answer of a dialog on the Dialogs page, and in the status bar.
answer :: Form1 -> String -> IO ()
answer form text = Label.setCaption (dialogResult form) text >> status form text

-- | Whether a dialog's @execute@ said OK.
ifOk :: IO Bool -> IO () -> IO ()
ifOk ask act = ask >>= \ok -> when ok act

-- | The text the Standard page's memo starts with (and 'resetMemoItemClick' puts back).
memoLines :: [String]
memoLines =
  [ "A memo holds several lines of plain text."
  , "Right-click it for its pop-up menu."
  , "The check box above turns word wrapping on and off: a long line like this one then wraps at the edge of the memo, or runs on past it."
  ]

-- ---------------------------------------------------------------------------------------------------------------
-- The window: pages, main menu and tool bar
-- ---------------------------------------------------------------------------------------------------------------

-- | The page control changed its page: say which one.
pagesChange :: Form1 -> IO ()
pagesChange form = do
  i <- PageControl.activePageIndex (pages form)
  status form ("Page " ++ show (i + 1) ++ " of the gallery")

-- | The View menu: pages are picked by index.
viewStandardItemClick :: Form1 -> IO ()
viewStandardItemClick form = () <$ PageControl.selectPageIndex (pages form) 0
viewDashboardItemClick :: Form1 -> IO ()
viewDashboardItemClick form = () <$ PageControl.selectPageIndex (pages form) 8
viewGraphicsItemClick :: Form1 -> IO ()
viewGraphicsItemClick form = () <$ PageControl.selectPageIndex (pages form) 7

-- | The button on the Menus page, and the same thing from the Dialogs page's point of view.
pageButtonClick :: Form1 -> IO ()
pageButtonClick form = () <$ PageControl.selectPageIndex (pages form) 6

-- | File > Exit closes the main form, which ends the program.
exitItemClick :: Form1 -> IO ()
exitItemClick form = () <$ Form.close (thisForm form)

-- | Help > About (the tool bar's About button too): a task dialog.
aboutItemClick :: Form1 -> IO ()
aboutItemClick form = do
  TaskDialog.setTitle (taskDialog1 form) "About the gallery"
  TaskDialog.setText (taskDialog1 form) "Every control of this window is in unit1.rfm; the handlers are in Unit1.hs."
  ifOk (TaskDialog.execute (taskDialog1 form)) (status form "About closed")

-- ---------------------------------------------------------------------------------------------------------------
-- Page 1, Standard: labels, buttons, choices, panels, shapes, memo, lists
-- ---------------------------------------------------------------------------------------------------------------

-- | Greets the name in the edit.
greetButtonClick :: Form1 -> IO ()
greetButtonClick form = do
  name <- Edit.text (nameEdit form)
  Label.setCaption (greetLabel form) ("Hello, " ++ (if null name then "stranger" else name) ++ "!")

-- | Both BitBtns share this handler; the sender tells which was pressed.
bitBtnClick :: Form1 -> BitBtn -> IO ()
bitBtnClick form sender = BitBtn.caption sender >>= \c -> status form ("Pressed the " ++ c ++ " button")

speedButtonClick :: Form1 -> IO ()
speedButtonClick form = status form "The speed button was pressed"

toggleBoxClick :: Form1 -> ToggleBox -> IO ()
toggleBoxClick form sender = do
  down <- ToggleBox.checked sender
  status form (if down then "The toggle box is down" else "The toggle box is up")

-- | The check box wraps or unwraps the memo's lines.
wrapCheckClick :: Form1 -> CheckBox -> IO ()
wrapCheckClick form sender = CheckBox.checked sender >>= Memo.setWordWrap (memo1 form)

triStateCheckClick :: Form1 -> CheckBox -> IO ()
triStateCheckClick form sender = CheckBox.state sender >>= \s -> status form ("Three-state check box: " ++ show s)

radioButtonClick :: Form1 -> IO ()
radioButtonClick form = status form "A radio button was picked"

-- | The radio group paints the color preview of the Standard page's lists group.
colorGroupSelectionChanged :: Form1 -> RadioGroup -> IO ()
colorGroupSelectionChanged form sender = do
  i <- RadioGroup.itemIndex sender
  let (name, color) = [("Red", "clRed"), ("Green", "clLime"), ("Blue", "clBlue")] !! clampIndex 3 i
  Shape.setBrushColor (colorPreview form) color
  status form ("Radio group: " ++ name)

styleGroupItemClick :: Form1 -> CheckGroup -> IO ()
styleGroupItemClick form _ = status form "A check group item was clicked"

-- | Popup menu of the memo.
clearMemoItemClick :: Form1 -> IO ()
clearMemoItemClick form = Memo.clear (memo1 form)
resetMemoItemClick :: Form1 -> IO ()
resetMemoItemClick form = Memo.setLines (memo1 form) memoLines

listBox1Click :: Form1 -> IO ()
listBox1Click form = ListBox.selectedText (listBox1 form) >>= \t -> status form ("List box: " ++ t)

comboBox1Select :: Form1 -> IO ()
comboBox1Select form = ComboBox.text (comboBox1 form) >>= \t -> status form ("Combo box: " ++ t)

scrollBar1Change :: Form1 -> IO ()
scrollBar1Change form = do
  p <- ScrollBar.position (scrollBar1 form)
  Label.setCaption (scrollLabel form) ("Scroll bar: " ++ show p)

checkListBox1ClickCheck :: Form1 -> IO ()
checkListBox1ClickCheck form = do
  ticked <- CheckListBox.checkedIndexes (checkListBox1 form)
  status form ("Checked rows: " ++ show (length ticked))

-- | The color box and the color list both color the preview shape.
colorBox1Change :: Form1 -> IO ()
colorBox1Change form = ColorBox.selected (colorBox1 form) >>= Shape.setBrushColor (colorPreview form)

colorListBox1Change :: Form1 -> IO ()
colorListBox1Change form = ColorListBox.selected (colorListBox1 form) >>= Shape.setBrushColor (colorPreview form)

-- ---------------------------------------------------------------------------------------------------------------
-- Page 2, Edits and pickers
-- ---------------------------------------------------------------------------------------------------------------

edit1Change :: Form1 -> Edit -> IO ()
edit1Change form sender = do
  t <- Edit.text sender
  Label.setCaption (echoLabel form) (show (length t) ++ " characters")

phoneEditChange :: Form1 -> MaskEdit -> IO ()
phoneEditChange form sender = MaskEdit.text sender >>= \t -> status form ("Phone: " ++ t)

spinEdit1Change :: Form1 -> SpinEdit -> IO ()
spinEdit1Change form sender = SpinEdit.value sender >>= \v -> status form ("Spin edit: " ++ show v)

floatSpinEdit1Change :: Form1 -> FloatSpinEdit -> IO ()
floatSpinEdit1Change form sender = FloatSpinEdit.value sender >>= \v -> status form ("Float spin edit: " ++ show v)

editButton1ButtonClick :: Form1 -> IO ()
editButton1ButtonClick form = Label.setCaption (pickedLabel form) "The edit's button was clicked"

-- | @AcceptFileName@ and @AcceptDirectory@ carry the chosen path as a 'Ccl.Args.StringArgs'; the control's own
-- text has it too, so these handlers just read it back.
fileNameEdit1AcceptFileName :: Form1 -> IO ()
fileNameEdit1AcceptFileName form = Label.setCaption (pickedLabel form) "A file name was accepted"

directoryEdit1AcceptDirectory :: Form1 -> IO ()
directoryEdit1AcceptDirectory form = Label.setCaption (pickedLabel form) "A folder was accepted"

datePicker1Change :: Form1 -> DateTimePicker -> IO ()
datePicker1Change form sender = DateTimePicker.date sender >>= Label.setCaption (pickedLabel form) . ("Date picker: " ++)

monthCalendar1Change :: Form1 -> MonthCalendar -> IO ()
monthCalendar1Change form sender = MonthCalendar.date sender >>= Label.setCaption (calendarLabel form) . ("Picked " ++)

-- | The track bar moves the progress bar and its label.
trackBar1Change :: Form1 -> TrackBar -> IO ()
trackBar1Change form sender = do
  p <- TrackBar.position sender
  ProgressBar.setPosition (progressBar1 form) p
  Label.setCaption (progressLabel form) ("Progress bar: " ++ show p ++ " %")

-- ---------------------------------------------------------------------------------------------------------------
-- Page 3, Lists and trees
-- ---------------------------------------------------------------------------------------------------------------

treeView1Change :: Form1 -> IO ()
treeView1Change form = do
  i <- TreeView.selected (treeView1 form)
  when (i >= 0) (TreeView.nodeText (treeView1 form) i >>= \t -> status form ("Tree node: " ++ t))

headerControl1SectionClick :: Form1 -> IO ()
headerControl1SectionClick form = status form "A header section was clicked"

listView1Click :: Form1 -> IO ()
listView1Click form = do
  i <- ListView.selected (listView1 form)
  when (i >= 0) $ do
    name <- ListView.caption (listView1 form) i
    year <- ListView.subItem (listView1 form) i 0
    status form (name ++ " is from " ++ year)

-- | A tab control changes what one label says (it does not hold pages of controls).
tabControl1Change :: Form1 -> TabControl -> IO ()
tabControl1Change form sender = do
  i <- TabControl.tabIndex sender
  Label.setCaption (tabLabel form) ("One control, several tabs. This is " ++ ["General", "Layout", "Colors"] !! clampIndex 3 i ++ ".")

innerPagesChange :: Form1 -> IO ()
innerPagesChange form = status form "The inner page control changed page"

-- | Next page, wrapping round.
innerNextButtonClick :: Form1 -> IO ()
innerNextButtonClick form = do
  i <- PageControl.activePageIndex (innerPages form)
  n <- PageControl.pageCount (innerPages form)
  () <$ PageControl.selectPageIndex (innerPages form) ((i + 1) `mod` n)

-- ---------------------------------------------------------------------------------------------------------------
-- Page 4, Grids
-- ---------------------------------------------------------------------------------------------------------------

-- | Fills the grid with a multiplication table ('multiplicationTable' is pure and tested); row 0 and column 0 are
-- the grid's fixed header cells.
fillGridButtonClick :: Form1 -> IO ()
fillGridButtonClick form = do
  cols <- StringGrid.colCount (stringGrid1 form)
  rows <- StringGrid.rowCount (stringGrid1 form)
  forM_ (zip [0 ..] (multiplicationTable rows cols)) $ \(r, line) ->
    forM_ (zip [0 ..] line) $ \(c, cell) -> StringGrid.setCell (stringGrid1 form) c r cell

clearGridButtonClick :: Form1 -> IO ()
clearGridButtonClick form = StringGrid.clear (stringGrid1 form)

-- | The event carries the cell; the typed arguments have a getter per field.
stringGrid1SelectCell :: Form1 -> StringGrid -> SelectCellArgs -> IO ()
stringGrid1SelectCell form sender args = do
  c <- selectCellCol args
  r <- selectCellRow args
  text <- StringGrid.cell sender c r
  Label.setCaption (gridLabel form) ("Cell (" ++ show c ++ ", " ++ show r ++ ") = " ++ show text)

-- ---------------------------------------------------------------------------------------------------------------
-- Page 5, Layout: nothing to do in code (that is the point of Align and Anchors); the splitter and a button report.
-- ---------------------------------------------------------------------------------------------------------------

splitter1Moved :: Form1 -> IO ()
splitter1Moved form = status form "The splitter was moved"

scrollButtonClick :: Form1 -> IO ()
scrollButtonClick form = status form "You scrolled the scroll box to reach this button"

-- ---------------------------------------------------------------------------------------------------------------
-- Page 6, Menus, actions, timer
-- ---------------------------------------------------------------------------------------------------------------

-- | The action runs from its button and from the Edit menu.
sayActionExecute :: Form1 -> IO ()
sayActionExecute form = logLine form "Hello from the action." >> status form "Action executed"

sayItemClick :: Form1 -> IO ()
sayItemClick = sayActionExecute

actionEnabledCheckClick :: Form1 -> CheckBox -> IO ()
actionEnabledCheckClick form sender = CheckBox.checked sender >>= Action.setEnabled (sayAction form)

timerCheckClick :: Form1 -> CheckBox -> IO ()
timerCheckClick form sender = CheckBox.checked sender >>= Timer.setEnabled (timer1 form)

-- | One tick a second: the progress bar counts 0 to 10 and round again (the form keeps the count, no variable).
timer1Timer :: Form1 -> IO ()
timer1Timer form = do
  n <- (\p -> (p + 1) `mod` 11) <$> ProgressBar.position (tickBar form)
  ProgressBar.setPosition (tickBar form) n
  Label.setCaption (tickLabel form) ("Ticks: " ++ show n)

balloonButtonClick :: Form1 -> IO ()
balloonButtonClick form = TrayIcon.showBalloonHint (trayIcon1 form) "Control Gallery" "Hello from the tray icon"

-- ---------------------------------------------------------------------------------------------------------------
-- Page 7, Dialogs
-- ---------------------------------------------------------------------------------------------------------------

-- | The three buttons of each of these (button, menu item, tool button) share one handler.
openButtonClick :: Form1 -> IO ()
openButtonClick form =
  ifOk (OpenDialog.execute (openDialog1 form)) $
    OpenDialog.fileName (openDialog1 form) >>= answer form . ("Open: " ++)
saveButtonClick :: Form1 -> IO ()
saveButtonClick form =
  ifOk (SaveDialog.execute (saveDialog1 form)) $
    SaveDialog.fileName (saveDialog1 form) >>= answer form . ("Save as: " ++)
folderButtonClick :: Form1 -> IO ()
folderButtonClick form =
  ifOk (SelectDirectoryDialog.execute (selectDirectoryDialog1 form)) $
    SelectDirectoryDialog.fileName (selectDirectoryDialog1 form) >>= answer form . ("Folder: " ++)
colorButtonClick :: Form1 -> IO ()
colorButtonClick form =
  ifOk (ColorDialog.execute (colorDialog1 form)) $ do
    c <- ColorDialog.color (colorDialog1 form)
    Memo.setColor (dialogMemo form) c
    answer form ("Color: " ++ c)
fontButtonClick :: Form1 -> IO ()
fontButtonClick form =
  ifOk (FontDialog.execute (fontDialog1 form)) $ do
    name <- FontDialog.fontName (fontDialog1 form)
    size <- FontDialog.fontSize (fontDialog1 form)
    answer form ("Font: " ++ name ++ ", " ++ show size ++ " pt")
findButtonClick :: Form1 -> IO ()
findButtonClick form = () <$ FindDialog.execute (findDialog1 form)
taskButtonClick :: Form1 -> IO ()
taskButtonClick form = do
  TaskDialog.setTitle (taskDialog1 form) "A task dialog"
  TaskDialog.setText (taskDialog1 form) "A task dialog has a title, text, buttons and an icon."
  ifOk (TaskDialog.execute (taskDialog1 form)) (answer form "Task dialog: answered")

-- | The Find dialog's @OnFind@: selects the first hit in the memo ('findIgnoringCase' is pure and tested).
findDialog1Find :: Form1 -> IO ()
findDialog1Find form = do
  needle <- FindDialog.findText (findDialog1 form)
  hay <- unlines <$> Memo.lines (dialogMemo form)
  case findIgnoringCase needle hay of
    Just i -> Memo.select (dialogMemo form) i (length needle) >> answer form ("Found at " ++ show i)
    Nothing -> answer form ("Not found: " ++ needle)

-- ---------------------------------------------------------------------------------------------------------------
-- Page 8, Graphics: a paint box draws with the canvas of its paint event
-- ---------------------------------------------------------------------------------------------------------------

-- | Draws a ring of circles ('ringPoints'), as many as the track bar says, on a rectangle with a diagonal.  The canvas keeps a
-- pen (outline) and a brush (fill); a color is an Int, @0xRRGGBB@.
paintBox1Paint :: Form1 -> PaintBox -> PaintArgs -> IO ()
paintBox1Paint form sender args = do
  let canvas = Canvas.fromArgs args
  w <- PaintBox.width sender
  h <- PaintBox.height sender
  n <- TrackBar.position (dotsTrack form)
  outline <- CheckBox.checked (outlineCheck form)
  Canvas.setBrush canvas 0xFFFFFF
  Canvas.fillRect canvas (Rect 0 0 w h)
  Canvas.setPen canvas 0x808080 1
  Canvas.rectangle canvas (Rect 0 0 (w - 1) (h - 1))
  Canvas.line canvas 0 0 (w - 1) (h - 1)
  let ring = min w h `div` 3
      dot = max 8 (ring `div` 3)
  forM_ (zip [0 ..] (ringPoints n ring (w `div` 2, h `div` 2))) $ \(k, (x, y)) -> do
    Canvas.setPen canvas 0x303030 1
    Canvas.setBrush canvas (if outline then 0xFFFFFF else shade k n)
    Canvas.ellipse canvas (Rect (x - dot) (y - dot) (x + dot) (y + dot))
  Canvas.setBrush canvas 0xFFFFFF
  Canvas.textOut canvas 8 8 (show n ++ " circles")

-- | The track bar and the check box only ask the box to paint again.
dotsTrackChange :: Form1 -> IO ()
dotsTrackChange form = PaintBox.repaint (paintBox1 form)

outlineCheckClick :: Form1 -> IO ()
outlineCheckClick form = PaintBox.repaint (paintBox1 form)

-- ---------------------------------------------------------------------------------------------------------------
-- Page 9, Dashboard
-- ---------------------------------------------------------------------------------------------------------------

kpiCardClick :: Form1 -> KpiCard -> IO ()
kpiCardClick form sender = KpiCard.title sender >>= \t -> status form ("KPI card: " ++ t)

-- | The track bar sets the gauges' values (the gauges animate to them).
loadTrackChange :: Form1 -> TrackBar -> IO ()
loadTrackChange form sender = do
  p <- TrackBar.position sender
  RadialGauge.setValue (cpuGauge form) (fromIntegral p)
  LinearGauge.setValue (memoryGauge form) (fromIntegral (p * 4 `div` 5))
  LinearGauge.setValue (diskGauge form) (fromIntegral (100 - p `div` 2))
  Label.setCaption (loadLabel form) ("Load: " ++ show p ++ " %")

-- ---------------------------------------------------------------------------------------------------------------
-- Page 11, Web view
-- ---------------------------------------------------------------------------------------------------------------

webButtonClick :: Form1 -> IO ()
webButtonClick form = WebView.setHtml (webView1 form) "<h2>Another page</h2><p>Written by <code>webButtonClick</code> in Unit1.hs.</p><ul><li>Haskell</li><li>CCL</li></ul>"
