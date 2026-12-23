import LocalAuthentication
import Foundation

let context = LAContext()
context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: CommandLine.arguments[1]) { verified, _ in
    exit(verified ? 0 : 1)
}
dispatchMain()
