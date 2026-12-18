-- | Event handlers of Form1 (unit1.rfm): the effectful shell around the pure core in lib/Counter.hs.
--
-- Final Forge adds a function here when you double-click an event; the rest of the file is yours.
-- The form's components are in Unit1Form.hs, which Final Forge keeps in step with the designer:
-- @countLabel form@ is the label.
module Unit1 where

import Counter
import Data.IORef (IORef, atomicModifyIORef', newIORef)
import qualified Ccl.Button as Button
import qualified Ccl.Label as Label
import System.IO.Unsafe (unsafePerformIO)
import Unit1Form

-- | The current model.  The handlers are plain functions and CCL calls them with nothing but the form,
-- so the one mutable thing in the program is this reference (the usual @NOINLINE@ idiom).  It is touched only
-- by 'dispatch'; everything inside it is immutable.
model :: IORef Model
model = unsafePerformIO (newIORef initial)
{-# NOINLINE model #-}

-- | The Elm loop: update the model with a message, then show the new view.
dispatch :: Form1 -> Msg -> IO ()
dispatch form msg = do
  m <- atomicModifyIORef' model (\old -> let new = update msg old in (new, new))
  render form (view m)

-- | Copies a 'View' into the controls (the only code that writes to them).
render :: Form1 -> View -> IO ()
render form v = do
  Label.setCaption (countLabel form) (viewCount v)
  Label.setCaption (historyLabel form) (viewHistory v)
  Button.setEnabled (undoButton form) (viewCanUndo v)

-- | Handles @OnClick@.
decButtonClick :: Form1 -> Button -> IO ()
decButtonClick form _sender = dispatch form Decrement

-- | Handles @OnClick@.
incButtonClick :: Form1 -> Button -> IO ()
incButtonClick form _sender = dispatch form Increment

-- | Handles @OnClick@.
resetButtonClick :: Form1 -> Button -> IO ()
resetButtonClick form _sender = dispatch form Reset

-- | Handles @OnClick@.
undoButtonClick :: Form1 -> Button -> IO ()
undoButtonClick form _sender = dispatch form Undo
