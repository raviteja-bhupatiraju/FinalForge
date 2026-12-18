-- | Event handlers of Form1 (unit1.rfm): the effectful shell around the pure core in lib/Todo.hs.
--
-- Final Forge adds a function here when you double-click an event; the rest of the file is yours.
-- The form's components are in Unit1Form.hs, which Final Forge keeps in step with the designer:
-- @itemsBox form@ is the list box.
module Unit1 where

import Control.Monad (when)
import Data.IORef (IORef, atomicModifyIORef', newIORef)
import qualified Ccl.Button as Button
import qualified Ccl.Edit as Edit
import qualified Ccl.Label as Label
import qualified Ccl.ListBox as ListBox
import System.IO.Unsafe (unsafePerformIO)
import Todo
import Unit1Form

-- | The current model: the one mutable thing in the program (a handler is a plain function that receives only
-- the form).  Only 'dispatch' touches it, and everything inside is immutable.
model :: IORef Model
model = unsafePerformIO (newIORef initial)
{-# NOINLINE model #-}

-- | The Elm loop: update the model with a message, then show the new view.
dispatch :: Form1 -> Msg -> IO ()
dispatch form msg = do
  m <- atomicModifyIORef' model (\old -> let new = update msg old in (new, new))
  render form (view m)

-- | Copies a 'View' into the controls.  The controls are a cache of the view; nothing reads them back.
render :: Form1 -> View -> IO ()
render form v = do
  selected <- ListBox.itemIndex (itemsBox form)
  ListBox.setItems (itemsBox form) (viewLines v)
  ListBox.setItemIndex (itemsBox form) (min selected (length (viewLines v) - 1))
  -- Setting the text fires OnChange: only do it when the model changed it (after Add).
  shown <- Edit.text (newItemEdit form)
  when (shown /= viewDraft v) (Edit.setText (newItemEdit form) (viewDraft v))
  Label.setCaption (statusLabel form) (viewStatus v)
  Button.setEnabled (addButton form) (viewCanAdd v)
  Button.setEnabled (clearButton form) (viewCanClear v)

-- | Handles @OnChange@ of the entry field: the model follows what is typed.
newItemEditChange :: Form1 -> Edit -> IO ()
newItemEditChange form edit = Edit.text edit >>= dispatch form . DraftChanged

-- | Handles @OnClick@.
addButtonClick :: Form1 -> Button -> IO ()
addButtonClick form _sender = dispatch form Add

-- | Handles @OnClick@: the selected row, if any.
toggleButtonClick :: Form1 -> Button -> IO ()
toggleButtonClick form _sender = do
  i <- ListBox.itemIndex (itemsBox form)
  when (i >= 0) (dispatch form (Toggle i))

-- | Handles @OnClick@.
removeButtonClick :: Form1 -> Button -> IO ()
removeButtonClick form _sender = do
  i <- ListBox.itemIndex (itemsBox form)
  when (i >= 0) (dispatch form (Remove i))

-- | Handles @OnClick@.
clearButtonClick :: Form1 -> Button -> IO ()
clearButtonClick form _sender = dispatch form ClearDone
