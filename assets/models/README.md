# Tracking models

- `face_detection_short_range.onnx`: MediaPipe BlazeFace short-range face detector.
- `face_landmark.onnx`: MediaPipe Face Mesh (468 landmarks).

Both are Google MediaPipe models released under the Apache License 2.0
(https://github.com/google-ai-edge/mediapipe/blob/master/LICENSE), converted
from the `.tflite` files shipped in the `mediapipe` 0.10.14 Python package to
ONNX with tf2onnx 1.17 (opset 13).

- `palm_detection.onnx`: MediaPipe palm detector (192x192).
- `hand_landmark.onnx`: MediaPipe hand landmarks (21 joints, 224x224).

These two are the ONNX conversions published by OpenCV Zoo under the Apache
License 2.0 (`palm_detection_mediapipe_2023feb.onnx` from
https://huggingface.co/opencv/palm_detection_mediapipe and
`handpose_estimation_mediapipe_2023feb.onnx` from
https://huggingface.co/opencv/handpose_estimation_mediapipe), of Google's
MediaPipe models.

All four are compiled into Snapera Live, so the app does not read these
files at runtime.
