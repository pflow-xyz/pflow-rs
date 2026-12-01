// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title ERC1155
/// @notice Generated from arcnet schema (version ERC-01155:1.0.0)
/// @dev This contract was auto-generated from a Petri net model
/// @dev IMPORTANT: This contract includes basic access control. Review and enhance for production use.

contract ERC1155 {
    // ============ Access Control ============
    // Basic ownership model. For production, consider OpenZeppelin's Ownable or AccessControl.

    address public contractOwner;

    error Unauthorized();
    error ZeroAddress();

    modifier onlyOwner() {
        if (msg.sender != contractOwner) revert Unauthorized();
        _;
    }

    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);

    // ============ State Variables ============

    uint256 public currentEpoch;
    uint256 internal eventSequence;
    mapping(uint256 => mapping(address => uint256)) public balances;
    mapping(address => mapping(address => bool)) internal operators;

    // ============ Events ============

    event SafeTransferFrom(uint256 epoch, uint256 seq, address indexed from, address indexed to, uint256 id);
    event SafeBatchTransferFrom(uint256 epoch, uint256 seq, address indexed from, address indexed to, uint256 id);
    event SetApprovalForAll(uint256 epoch, uint256 seq, address indexed owner, address operator, bool isApproved);
    event Mint(uint256 epoch, uint256 seq, address indexed to, uint256 id);
    event MintBatch(uint256 epoch, uint256 seq, address indexed to, uint256 id);
    event Burn(uint256 epoch, uint256 seq, address indexed from, uint256 id);
    event BurnBatch(uint256 epoch, uint256 seq, address indexed from, uint256 id);

    // ============ Constructor ============

    constructor() {
        contractOwner = msg.sender;
        emit OwnershipTransferred(address(0), msg.sender);
    }

    // ============ safeTransferFrom ============

    function safeTransferFrom(address from, address to, uint256 id, uint256 amount) external {
        require(balances[id][from] >= amount, "insufficient balance");
        require(msg.sender == from || operators[from][msg.sender], "not authorized");

        balances[id][from] -= amount;
        balances[id][to] += amount;

        emit SafeTransferFrom(currentEpoch, eventSequence++, from, to, id);
    }

    // ============ safeBatchTransferFrom ============

    function safeBatchTransferFrom(address from, address to, uint256 id, uint256 amount) external {
        require(msg.sender == from || operators[from][msg.sender], "not authorized");

        balances[id][from] -= amount;
        balances[id][to] += amount;

        emit SafeBatchTransferFrom(currentEpoch, eventSequence++, from, to, id);
    }

    // ============ setApprovalForAll ============

    function setApprovalForAll(address owner, address operator, bool isApproved) external {
        operators[owner][operator] = isApproved;

        emit SetApprovalForAll(currentEpoch, eventSequence++, owner, operator, isApproved);
    }

    // ============ mint ============

    function mint(address to, uint256 id, uint256 amount) external onlyOwner {
        balances[id][to] += amount;

        emit Mint(currentEpoch, eventSequence++, to, id);
    }

    // ============ mintBatch ============

    function mintBatch(address to, uint256 id, uint256 amount) external {
        balances[id][to] += amount;

        emit MintBatch(currentEpoch, eventSequence++, to, id);
    }

    // ============ burn ============

    function burn(address from, uint256 id, uint256 amount) external {
        require(balances[id][from] >= amount, "insufficient balance");
        require(msg.sender == from || operators[from][msg.sender], "not authorized");

        balances[id][from] -= amount;

        emit Burn(currentEpoch, eventSequence++, from, id);
    }

    // ============ burnBatch ============

    function burnBatch(address from, uint256 id, uint256 amount) external {
        require(msg.sender == from || operators[from][msg.sender], "not authorized");

        balances[id][from] -= amount;

        emit BurnBatch(currentEpoch, eventSequence++, from, id);
    }

    // ============ View Functions ============

    function balanceOf(address account, uint256 id) external view returns (uint256) {
        return balances[id][account];
    }

    // ============ Admin Functions ============

    /// @notice Transfer ownership to a new address
    /// @param newOwner The address to transfer ownership to
    function transferOwnership(address newOwner) external onlyOwner {
        if (newOwner == address(0)) revert ZeroAddress();
        emit OwnershipTransferred(contractOwner, newOwner);
        contractOwner = newOwner;
    }

    /// @notice Renounce ownership (BE CAREFUL - this is irreversible)
    function renounceOwnership() external onlyOwner {
        emit OwnershipTransferred(contractOwner, address(0));
        contractOwner = address(0);
    }

    // ============ Testing Helpers ============
    // WARNING: Remove these before deploying to mainnet.

    address internal originalOwner;
    address internal previousOwner;

    /// @notice Allows any caller to become the contract owner (TESTING ONLY)
    function unsafeBecomeOwner() external {
        if (originalOwner == address(0)) {
            originalOwner = contractOwner;
        }
        previousOwner = contractOwner;
        emit OwnershipTransferred(contractOwner, msg.sender);
        contractOwner = msg.sender;
    }

    function unsafeRestoreOwner() external {
        emit OwnershipTransferred(contractOwner, previousOwner);
        contractOwner = previousOwner;
    }

    function unsafeRestoreOriginalOwner() external {
        emit OwnershipTransferred(contractOwner, originalOwner);
        contractOwner = originalOwner;
    }

}
