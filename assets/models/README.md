# Face tracking models

- `face_detection_short_range.onnx`: MediaPipe BlazeFace short-range face detector.
- `face_landmark.onnx`: MediaPipe Face Mesh (468 landmarks).

Both are Google MediaPipe models released under the Apache License 2.0
(https://github.com/google-ai-edge/mediapipe/blob/master/LICENSE), converted
from the `.tflite` files shipped in the `mediapipe` 0.10.14 Python package to
ONNX with tf2onnx 1.17 (opset 13). They are compiled into the Snapera binary,
so the app does not read these files at runtime.
